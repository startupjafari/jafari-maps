//! What the server keeps, independent of the database behind it.
//!
//! Every method that touches an organization's data takes the organization,
//! and an implementation must restrict the query itself by it: an id from
//! another organization is [`StoreError::NotFound`], like an unknown one.
//! Changes that belong in the audit log take the event and write it in the
//! same transaction, so neither can exist without the other.
//!
//! Methods block; the server calls them on the blocking pool.

mod sqlite;

pub use sqlite::SqliteStore;

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Ordered: a later role includes the earlier ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Editor,
    Admin,
    Owner,
}

impl Role {
    pub const ALL: [Self; 4] = [Self::Viewer, Self::Editor, Self::Admin, Self::Owner];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    /// Whether this role may create, change or remove a user with `target`:
    /// owners everyone, others only roles below their own.
    pub fn manages(self, target: Self) -> bool {
        self == Self::Owner || (self >= Self::Admin && target < self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "tiles")]
    Tiles,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "routing")]
    Routing,
    #[serde(rename = "layers:read")]
    LayersRead,
    #[serde(rename = "layers:write")]
    LayersWrite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Org {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct User {
    pub id: String,
    pub login: String,
    pub name: String,
    pub role: Role,
    pub disabled: bool,
    pub created: i64,
    pub last_login: Option<i64>,
}

/// A user together with the organization: everything a session needs.
#[derive(Clone, Debug)]
pub struct Account {
    pub org: Org,
    pub user: User,
}

#[derive(Clone, Debug, Default)]
pub struct UserPatch {
    pub name: Option<String>,
    pub role: Option<Role>,
    /// Already hashed.
    pub password: Option<String>,
    pub disabled: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct ApiKey {
    pub id: String,
    pub org: String,
    pub name: String,
    /// The first characters of the key, to recognize it in a list.
    pub prefix: String,
    pub scopes: Vec<Scope>,
    pub rate_per_min: u32,
    pub allowed_origins: Vec<String>,
    pub expires_at: Option<i64>,
    pub created: i64,
}

impl ApiKey {
    pub fn expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|t| t <= now)
    }
}

/// The encrypted part of a favourite place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaceData {
    pub name: String,
    pub note: String,
    pub position: [f64; 2],
    pub color: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Place {
    pub id: String,
    pub created: i64,
    pub data: PlaceData,
}

#[derive(Clone, Debug)]
pub struct LayerInfo {
    pub id: String,
    /// Stored encrypted.
    pub name: String,
    pub features: u64,
    pub bytes: u64,
    pub created: i64,
    pub updated: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    User,
    Key,
    System,
    Anonymous,
}

impl ActorKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Key => "key",
            Self::System => "system",
            Self::Anonymous => "anonymous",
        }
    }
}

/// Something to be recorded. Never put coordinates, search text, names of
/// places or layers, or anything typed into a password form in here.
#[derive(Clone, Debug)]
pub struct AuditEvent {
    /// `None` for events of the whole server.
    pub org: Option<String>,
    pub actor: ActorKind,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub action: &'static str,
    pub target: Option<String>,
    pub ip: Option<String>,
    pub details: serde_json::Value,
}

impl AuditEvent {
    pub fn system(action: &'static str) -> Self {
        Self {
            org: None,
            actor: ActorKind::System,
            actor_id: None,
            actor_name: None,
            action,
            target: None,
            ip: None,
            details: serde_json::json!({}),
        }
    }

    pub fn target(mut self, id: impl Into<String>) -> Self {
        self.target = Some(id.into());
        self
    }

    pub fn details(mut self, v: serde_json::Value) -> Self {
        self.details = v;
        self
    }
}

#[derive(Clone, Debug)]
pub struct AuditRecord {
    pub seq: i64,
    pub time: i64,
    pub actor: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub ip: Option<String>,
    pub details: serde_json::Value,
}

/// Result of checking the whole audit chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditCheck {
    Intact {
        entries: u64,
    },
    /// The first entry that does not fit, or one past the end when entries
    /// were removed from the tail.
    Broken {
        seq: i64,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    #[error("the login is taken")]
    LoginTaken,
    #[error("the last owner must stay")]
    LastOwner,
    #[error("the role does not allow this")]
    Forbidden,
    #[error("the quota is used up")]
    Quota,
    #[error("already configured")]
    AlreadyConfigured,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// Sessions end after this long without use…
pub const SESSION_IDLE: i64 = 7 * 86_400;
/// …and in any case after this long.
pub const SESSION_MAX: i64 = 30 * 86_400;

pub trait Store: Send + Sync {
    fn ping(&self) -> Result<()>;
    /// Stable random secret for signing things that never leave the server.
    fn server_secret(&self) -> [u8; 32];

    fn configured(&self) -> Result<bool>;
    /// Creates an organization with its owner. With `first` it fails when any
    /// organization exists (checked in the same transaction).
    fn create_org(
        &self,
        org: &Org,
        owner: &User,
        password: &str,
        first: bool,
        e: AuditEvent,
    ) -> Result<()>;

    /// The account and its password hash.
    fn account_by_login(&self, login: &str) -> Result<Option<(Account, String)>>;
    fn session_create(&self, hash: &[u8; 32], user: &str, now: i64, e: AuditEvent) -> Result<()>;
    /// `None` when unknown, expired or the user is disabled.
    fn session_account(&self, hash: &[u8; 32], now: i64) -> Result<Option<Account>>;
    fn session_delete(&self, hash: &[u8; 32], e: AuditEvent) -> Result<()>;

    fn users(&self, org: &str) -> Result<Vec<User>>;
    fn user_create(&self, org: &str, user: &User, password: &str, e: AuditEvent) -> Result<()>;
    /// `actor` must be allowed to manage both the old and the new role.
    /// Changing role, password or state ends the user's sessions.
    fn user_update(
        &self,
        org: &str,
        id: &str,
        patch: &UserPatch,
        actor: Role,
        e: AuditEvent,
    ) -> Result<User>;
    fn user_delete(&self, org: &str, id: &str, actor: Role, e: AuditEvent) -> Result<()>;
    /// A user's own password; ends all sessions but `keep`.
    fn password_change(
        &self,
        org: &str,
        id: &str,
        password: &str,
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<()>;

    fn keys(&self, org: &str) -> Result<Vec<ApiKey>>;
    fn key_create(&self, key: &ApiKey, hash: &[u8; 32], e: AuditEvent) -> Result<()>;
    fn key_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()>;
    fn key_by_hash(&self, hash: &[u8; 32]) -> Result<Option<ApiKey>>;
    /// Origins allowed by any valid key: the answer to CORS preflights,
    /// which do not carry the key.
    fn key_origins(&self, now: i64) -> Result<Vec<String>>;

    fn places(&self, org: &str, user: &str) -> Result<Vec<Place>>;
    fn place_create(&self, org: &str, user: &str, p: &Place, quota: u32) -> Result<()>;
    fn place_update(
        &self,
        org: &str,
        user: &str,
        id: &str,
        change: &dyn Fn(&mut PlaceData),
    ) -> Result<Place>;
    fn place_delete(&self, org: &str, user: &str, id: &str) -> Result<()>;

    fn layers(&self, org: &str) -> Result<Vec<LayerInfo>>;
    fn layer_get(&self, org: &str, id: &str) -> Result<(LayerInfo, Vec<u8>)>;
    fn layer_create(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
        quota: u32,
        e: AuditEvent,
    ) -> Result<()>;
    /// Replaces everything but `created`; returns the stored description.
    fn layer_replace(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
        e: AuditEvent,
    ) -> Result<LayerInfo>;
    fn layer_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()>;

    fn audit(&self, e: AuditEvent) -> Result<()>;
    /// Newest first: the organization's events and changes of map data.
    fn audit_list(&self, org: &str, before: Option<i64>, limit: u32) -> Result<Vec<AuditRecord>>;
    fn audit_verify(&self) -> Result<AuditCheck>;

    /// A consistent copy of everything while the server keeps working.
    fn snapshot(&self, to: &Path) -> Result<()>;
}

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
