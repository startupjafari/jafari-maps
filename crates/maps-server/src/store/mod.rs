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

pub use sqlite::{SqliteStore, access_or_owner, create_private};

use crate::totp::Code;
use serde::{Deserialize, Serialize};
use std::path::Path;
use zeroize::Zeroizing;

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
    #[serde(rename = "tracks:read")]
    TracksRead,
    #[serde(rename = "tracks:write")]
    TracksWrite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Org {
    pub id: String,
    pub name: String,
}

/// Where the password and the role of a user are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Local,
    Ldap,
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
    /// Whether signing in takes a second factor.
    pub totp: bool,
    pub origin: Origin,
}

/// Somebody the directory has just vouched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryUser {
    /// Never given to another person, unlike the login.
    pub directory_id: String,
    pub login: String,
    pub name: String,
    pub role: Role,
}

/// A user together with the organization: everything a session needs.
#[derive(Clone, Debug)]
pub struct Account {
    pub org: Org,
    /// The oldest organization of the server; its administrators manage what
    /// all organizations share.
    pub first_org: bool,
    pub user: User,
}

#[derive(Clone, Debug, Default)]
pub struct UserPatch {
    pub name: Option<String>,
    pub role: Option<Role>,
    /// Already hashed.
    pub password: Option<String>,
    pub disabled: Option<bool>,
    /// Takes the second factor away from somebody who lost it.
    pub reset_totp: bool,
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

/// Who may see a layer. Changing it takes the role of an editor as well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerAccess {
    pub role: Role,
    /// Only these users of the organization; `None`: all with the role.
    #[serde(default)]
    pub users: Option<Vec<String>>,
}

impl Default for LayerAccess {
    fn default() -> Self {
        Self {
            role: Role::Viewer,
            users: None,
        }
    }
}

/// A layer of the catalogue made by an administrator: a selection from the
/// classes of the map or from one source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    /// `theme-…`, so that it is never the id of a source or a built-in layer.
    pub id: String,
    pub names: std::collections::BTreeMap<String, String>,
    pub group: String,
    pub color: String,
    pub icon: String,
    pub classes: Vec<String>,
    pub source: Option<String>,
    pub filter: ThemeFilter,
    pub min_zoom: u8,
    /// `None`: everybody who sees the map.
    pub access: Option<LayerAccess>,
}

/// Empty lists select everything.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ThemeFilter {
    /// Of a source.
    pub categories: Vec<String>,
    /// Of map objects: `amenity=dentist`.
    pub kind: Vec<String>,
}

/// Settings of access by source. A missing one: the default for the source;
/// `None`: opened to everybody who sees the map.
pub type SourceAccess = std::collections::BTreeMap<String, Option<LayerAccess>>;

/// What happened to installed data.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub id: i64,
    pub time: i64,
    /// Login of the person.
    pub actor: Option<String>,
    /// `map` or `layers`.
    pub kind: String,
    /// `install`, `activate`, `rollback` or `delete`.
    pub action: String,
    /// The dataset or the sources.
    pub target: String,
    pub version: Option<String>,
    /// What was in use before.
    pub previous: Option<String>,
    pub package: Option<String>,
    /// Allowed although it is older than what was in use.
    pub older: bool,
    pub error: Option<String>,
}

/// Who asks for a layer: a user, or an API key with the role it stands for.
#[derive(Clone, Debug)]
pub struct Reader {
    pub role: Role,
    pub user: Option<String>,
}

impl LayerAccess {
    /// Owners see everything: otherwise a layer whose only users are gone
    /// could not be deleted by anybody.
    pub fn allows(&self, r: &Reader) -> bool {
        let listed = match (&self.users, &r.user) {
            (None, _) => true,
            (Some(list), Some(id)) => list.contains(id),
            (Some(_), None) => false,
        };
        r.role == Role::Owner || (r.role >= self.role && listed)
    }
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
    pub access: LayerAccess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub const ALL: [Self; 6] = [
        Self::Queued,
        Self::Running,
        Self::Paused,
        Self::Done,
        Self::Failed,
        Self::Cancelled,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// Long work on map data; survives a restart.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    /// The organization of whoever asked for it, for the audit log.
    pub org: String,
    /// Login of that person, for the history.
    pub actor: Option<String>,
    pub spec: crate::jobs::Spec,
    pub state: JobState,
    pub done: u64,
    pub total: u64,
    /// An error code of the API.
    pub error: Option<String>,
    pub created: i64,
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
    #[error("a user in the access is unknown")]
    UnknownUser,
    #[error("the directory keeps this")]
    Directory,
    #[error("the second factor is on already")]
    TotpEnabled,
    #[error("the second factor is off")]
    TotpDisabled,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// Sessions end after this long without use…
pub const SESSION_IDLE: i64 = 7 * 86_400;
/// …and in any case after this long.
pub const SESSION_MAX: i64 = 30 * 86_400;

pub trait Store:
    crate::events::store::EventStore
    + crate::desk::store::DeskStore
    + crate::outbox::store::OutboxStore
    + crate::outbox::duty::DutyStore
    + Send
    + Sync
{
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
    /// `factor`: the second factor was checked. Without it the session of a
    /// user who has one is refused.
    fn session_create(
        &self,
        hash: &[u8; 32],
        user: &str,
        proof: &Proof,
        now: i64,
        e: AuditEvent,
    ) -> Result<()>;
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

    /// Keeps a secret until the first code proves that the application has it.
    fn totp_begin(&self, org: &str, id: &str, secret: &[u8]) -> Result<()>;
    /// Turns the second factor on when the code fits; ends all sessions but
    /// `keep`.
    fn totp_confirm(
        &self,
        org: &str,
        id: &str,
        code: &Code,
        recovery: &[String],
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<bool>;
    /// Checks a code and uses it up. The event is written for a recovery code.
    fn totp_use(&self, org: &str, id: &str, code: &Code, e: AuditEvent) -> Result<bool>;
    /// Turns the second factor off when the code fits; ends all sessions but
    /// `keep`.
    fn totp_disable(
        &self,
        org: &str,
        id: &str,
        code: &Code,
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<bool>;

    /// Finds or creates the user a directory vouched for and takes over the
    /// login, name and role. [`StoreError::LoginTaken`] when the login belongs
    /// to somebody else, local or from the directory.
    fn directory_sign_in(
        &self,
        org: Option<&str>,
        who: &DirectoryUser,
        ip: String,
    ) -> Result<Account>;
    /// Users from the directory who have sessions, with their organization
    /// and directory id.
    fn directory_sessions(&self) -> Result<Vec<(String, User, String)>>;
    /// The present role by the directory; `None` ends the access. Sessions
    /// end in both cases.
    fn directory_change(&self, org: &str, id: &str, role: Option<Role>) -> Result<()>;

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

    /// Layers that `who` may not see do not exist for these methods.
    fn layers(&self, org: &str, who: &Reader) -> Result<Vec<LayerInfo>>;
    fn layer_get(&self, org: &str, who: &Reader, id: &str) -> Result<(LayerInfo, Vec<u8>)>;
    /// [`StoreError::UnknownUser`] when the access names somebody who is not
    /// in the organization.
    fn layer_create(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
        quota: u32,
        e: AuditEvent,
    ) -> Result<()>;
    /// Replaces everything but `created`, and the access only when it is
    /// given; returns the stored description.
    fn layer_replace(
        &self,
        org: &str,
        who: &Reader,
        info: &LayerInfo,
        body: &[u8],
        access: Option<&LayerAccess>,
        e: AuditEvent,
    ) -> Result<LayerInfo>;
    fn layer_access(
        &self,
        org: &str,
        who: &Reader,
        id: &str,
        access: &LayerAccess,
        e: AuditEvent,
    ) -> Result<LayerInfo>;
    fn layer_delete(&self, org: &str, who: &Reader, id: &str, e: AuditEvent) -> Result<()>;

    /// The oldest organization: common data belongs to its administrators.
    fn first_org(&self) -> Result<Option<String>>;
    fn source_access(&self) -> Result<SourceAccess>;
    /// `org`: whose users the access may name.
    fn source_access_set(
        &self,
        org: &str,
        source: &str,
        access: Option<&LayerAccess>,
        e: AuditEvent,
    ) -> Result<()>;
    /// The source is gone; its themes go with it.
    fn source_forget(&self, source: &str, e: AuditEvent) -> Result<()>;
    fn themes(&self) -> Result<Vec<Theme>>;
    /// Creates or replaces.
    fn theme_put(&self, org: &str, t: &Theme, quota: usize, e: AuditEvent) -> Result<()>;
    fn theme_delete(&self, id: &str, e: AuditEvent) -> Result<()>;

    fn change_add(&self, c: &Change) -> Result<()>;
    /// Newest first.
    fn changes(&self, limit: u32) -> Result<Vec<Change>>;
    /// Small facts of the server itself, not secret.
    fn fact(&self, key: &str) -> Result<Option<String>>;
    fn fact_set(&self, key: &str, value: &str) -> Result<()>;
    /// The token shown to the repository of updates at `url`, encrypted. It
    /// belongs to that address: another one does not get it.
    fn updates_token(&self, url: &str) -> Result<Option<Zeroizing<String>>>;
    /// `None` forgets it, and so does every change those of other addresses.
    fn updates_token_set(&self, url: &str, token: Option<&str>, e: AuditEvent) -> Result<()>;

    /// All jobs, oldest first.
    fn jobs(&self) -> Result<Vec<Job>>;
    /// Stores a new job or the present state of a known one. Old finished
    /// jobs are forgotten.
    fn job_put(&self, job: &Job, e: Option<AuditEvent>) -> Result<()>;

    fn audit(&self, e: AuditEvent) -> Result<()>;
    /// Newest first: the organization's events and changes of map data.
    fn audit_list(&self, org: &str, before: Option<i64>, limit: u32) -> Result<Vec<AuditRecord>>;
    fn audit_verify(&self) -> Result<AuditCheck>;

    /// A consistent copy of everything while the server keeps working.
    fn snapshot(&self, to: &Path) -> Result<()>;
}

/// What somebody has shown to get a session.
#[derive(Clone, Default)]
pub struct Proof {
    /// The stored hash that the password was compared with; `None` when it
    /// was not checked here.
    pub password: Option<String>,
    /// A code of the second factor.
    pub factor: bool,
}

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}
