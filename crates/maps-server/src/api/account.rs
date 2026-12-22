//! First start, signing in and out, the own password.

use super::{bad_login, login, text};
use crate::App;
use crate::auth::{Ip, Principal, cookie};
use crate::crypto::{self, new_id, new_token, token_hash};
use crate::error::{ApiError, ApiResult, Body};
use crate::net::Guesser;
use crate::store::{Account, ActorKind, AuditEvent, Org, Role, SESSION_MAX, User, now};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;
use zeroize::Zeroizing;

fn me_json(a: &Account) -> Value {
    json!({
        "user": { "id": a.user.id, "login": a.user.login, "name": a.user.name, "role": a.user.role },
        "organization": { "id": a.org.id, "name": a.org.name },
    })
}

pub async fn status(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    let configured = app.db(|s| s.configured()).await?;
    Ok(Json(json!({
        "setup_required": !configured,
        "public_access": app.config.public_access,
        "version": env!("CARGO_PKG_VERSION"),
    })))
}

pub async fn me(Extension(p): Extension<Principal>) -> ApiResult<Json<Value>> {
    Ok(Json(me_json(p.account()?)))
}

impl App {
    /// Password hashing is slow and takes 19 MiB, so few run at once.
    pub async fn hashing<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> ApiResult<T> {
        let permit = tokio::time::timeout(
            Duration::from_secs(10),
            self.hash_permits.clone().acquire_owned(),
        )
        .await
        .map_err(|_| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "overloaded",
                "too many sign-ins are waiting",
            )
            .retry(5)
        })?
        .map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit; // held until the work is really over
            f()
        })
        .await
        .map_err(ApiError::internal)
    }

    pub async fn hash_password(
        &self,
        login: &str,
        password: Zeroizing<String>,
    ) -> ApiResult<String> {
        crypto::check_password(login, &password)
            .map_err(|m| ApiError::new(StatusCode::BAD_REQUEST, "invalid_password", m))?;
        self.hashing(move || crypto::hash_password(&password))
            .await?
            .map_err(ApiError::internal)
    }

    /// Opens a session and returns the response with its cookies.
    async fn start_session(
        &self,
        account: Account,
        ip: Ip,
        headers: &HeaderMap,
        action: &'static str,
        status: StatusCode,
    ) -> ApiResult<Response> {
        let token = new_token();
        let hash = token_hash(&token);
        let body = me_json(&account);
        let login = account.user.login.clone();
        let user = account.user.id.clone();
        let p = Principal::User {
            account: Arc::new(account),
            session: hash,
        };
        let e = p.event(action, ip);
        // The previous session of this browser is over.
        let old = cookie(headers, self.session_cookie_name()).map(token_hash);
        let ended = p.event("logout", ip);
        self.db_auth(move |s| {
            if let Some(old) = old {
                s.session_delete(&old, ended)?;
            }
            s.session_create(&hash, &user, now(), e)
        })
        .await?;
        let mut r = (status, Json(body)).into_response();
        let h = r.headers_mut();
        h.append(
            header::SET_COOKIE,
            self.cookie(self.session_cookie_name(), &token, SESSION_MAX),
        );
        h.append(
            header::SET_COOKIE,
            self.cookie(
                self.device_cookie_name(),
                &self.device_token(&login, crypto::random()),
                365 * 86_400,
            ),
        );
        Ok(r)
    }

    fn device_mac(&self, login: &str, nonce: &[u8; 16]) -> blake3::Hash {
        let mut h = blake3::Hasher::new_keyed(&self.store.server_secret());
        h.update(b"device").update(nonce).update(login.as_bytes());
        h.finalize()
    }

    fn device_token(&self, login: &str, nonce: [u8; 16]) -> String {
        format!("{}{}", crypto::hex(&nonce), self.device_mac(login, &nonce))
    }

    /// Who to blame for a failed sign-in: this browser when it has signed in
    /// to the account before, else its address.
    fn guesser(&self, login: &str, ip: Ip, headers: &HeaderMap) -> Guesser {
        let device = cookie(headers, self.device_cookie_name()).and_then(|v| {
            let (nonce, mac) = v.split_at_checked(32)?;
            let n = blake3::Hash::from_hex(format!("{nonce}{nonce}")).ok()?;
            let nonce: [u8; 16] = n.as_bytes()[..16].try_into().ok()?;
            // Comparing `blake3::Hash` takes constant time.
            (blake3::Hash::from_hex(mac).ok()? == self.device_mac(login, &nonce)).then_some(nonce)
        });
        match device {
            Some(n) => Guesser::Device(n),
            None => Guesser::Ip(crate::net::ip_bucket(ip.0)),
        }
    }

    fn attempt(&self, g: &Guesser) -> ApiResult<()> {
        self.guesses.attempt(g).map_err(|s| {
            self.metrics.rate_limited.fetch_add(1, Relaxed);
            ApiError::rate_limited(s)
        })
    }
}

#[derive(Deserialize)]
pub struct Setup {
    token: String,
    organization: String,
    login: String,
    name: String,
    password: Zeroizing<String>,
}

pub async fn setup(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    headers: HeaderMap,
    Body(b): Body<Setup>,
) -> ApiResult<Response> {
    let g = Guesser::Ip(crate::net::ip_bucket(ip.0));
    app.attempt(&g)?;
    if app.db(|s| s.configured()).await? {
        app.guesses.success(&g);
        return Err(crate::store::StoreError::AlreadyConfigured.into());
    }
    // `blake3::Hash` compares in constant time.
    if app.setup_token != Some(blake3::hash(b.token.trim().as_bytes())) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_setup_token",
            "the token is in the console of the server",
        ));
    }
    app.guesses.success(&g);
    let account = new_account(&b.organization, &b.login, &b.name)?;
    let password = app.hash_password(&account.user.login, b.password).await?;
    let e = setup_event(&account, ActorKind::Anonymous, Some(ip));
    let a = account.clone();
    app.db_auth(move |s| s.create_org(&a.org, &a.user, &password, true, e))
        .await?;
    app.start_session(account, ip, &headers, "login", StatusCode::CREATED)
        .await
}

/// Checks the input for a new organization with its owner.
pub fn new_account(org: &str, owner_login: &str, name: &str) -> ApiResult<Account> {
    Ok(Account {
        org: Org {
            id: new_id(),
            name: text(org, "the organization name", 120)?,
        },
        user: User {
            id: new_id(),
            login: login(owner_login).ok_or_else(bad_login)?,
            name: text(name, "the name", 120)?,
            role: Role::Owner,
            disabled: false,
            created: now(),
            last_login: None,
        },
    })
}

pub fn setup_event(a: &Account, actor: ActorKind, ip: Option<Ip>) -> AuditEvent {
    let mut e = AuditEvent::system("org.create")
        .target(&a.org.id)
        .details(json!({ "owner": a.user.id }));
    e.actor = actor;
    e.org = Some(a.org.id.clone());
    e.ip = ip.map(|i| i.0.to_string());
    e
}

#[derive(Deserialize)]
pub struct Login {
    login: String,
    password: Zeroizing<String>,
}

pub async fn sign_in(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    headers: HeaderMap,
    Body(b): Body<Login>,
) -> ApiResult<Response> {
    // A malformed login goes the same way as an unknown one.
    let name = login(&b.login).unwrap_or_default();
    let g = app.guesser(&name, ip, &headers);
    app.attempt(&g)?;
    let found = app.db(move |s| s.account_by_login(&name)).await?;
    let (account, hash) = found.unzip();
    let password = b.password;
    let ok = app
        .hashing(move || {
            password.chars().count() <= crypto::MAX_PASSWORD
                && crypto::verify_password(hash.as_deref(), &password)
        })
        .await?;
    match account {
        Some(a) if ok && !a.user.disabled => {
            app.guesses.success(&g);
            app.start_session(a, ip, &headers, "login", StatusCode::OK)
                .await
        }
        account => {
            app.metrics.login_failures.fetch_add(1, Relaxed);
            // The typed login is not recorded: people type passwords there.
            let mut e = Principal::Anonymous.event("login.failure", ip);
            if let Some(a) = account {
                e.org = Some(a.org.id);
                e.target = Some(a.user.id);
            }
            app.db(move |s| s.audit(e)).await?;
            Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "wrong login or password",
            ))
        }
    }
}

pub async fn sign_out(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Response> {
    if let Principal::User { session, .. } = &p {
        let (hash, e) = (*session, p.event("logout", ip));
        app.db_auth(move |s| s.session_delete(&hash, e)).await?;
    }
    let mut r = StatusCode::NO_CONTENT.into_response();
    r.headers_mut().append(
        header::SET_COOKIE,
        app.cookie(app.session_cookie_name(), "", 0),
    );
    Ok(r)
}

#[derive(Deserialize)]
pub struct Password {
    current: Zeroizing<String>,
    new: Zeroizing<String>,
}

pub async fn password(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Password>,
) -> ApiResult<StatusCode> {
    let Principal::User { account, session } = &p else {
        return Err(ApiError::unauthorized());
    };
    // A stolen session must not become a way to guess the password.
    let mut id = [0; 16];
    id.copy_from_slice(&session[..16]);
    let g = Guesser::Device(id);
    app.attempt(&g)?;
    let name = account.user.login.clone();
    let hash = app
        .db(move |s| s.account_by_login(&name))
        .await?
        .map(|(_, h)| h);
    let current = b.current;
    let ok = app
        .hashing(move || crypto::verify_password(hash.as_deref(), &current))
        .await?;
    if !ok {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_password",
            "the current password is wrong",
        ));
    }
    app.guesses.success(&g);
    let hash = app.hash_password(&account.user.login, b.new).await?;
    let (org, user, keep) = (account.org.id.clone(), account.user.id.clone(), *session);
    let e = p.event("password.change", ip).target(&user);
    app.db_auth(move |s| s.password_change(&org, &user, &hash, &keep, e))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
