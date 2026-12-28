//! First start, signing in and out, the own password.

use super::{bad_login, login, text};
use crate::App;
use crate::auth::{Ip, Principal, cookie};
use crate::crypto::{self, new_id, new_token, token_hash};
use crate::error::{ApiError, ApiResult, Body};
use crate::ldap::Failure;
use crate::net::Guesser;
use crate::store::{
    Account, ActorKind, AuditEvent, Org, Origin, Proof, Role, SESSION_MAX, StoreError, User, now,
};
use crate::totp::{self, Code};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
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
        "user": {
            "id": a.user.id, "login": a.user.login, "name": a.user.name, "role": a.user.role,
            "totp": a.user.totp, "origin": a.user.origin,
        },
        "organization": { "id": a.org.id, "name": a.org.name },
    })
}

pub async fn status(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    let configured = app.db(|s| s.configured()).await?;
    Ok(Json(json!({
        "setup_required": !configured,
        "public_access": app.config.public_access,
        "version": env!("CARGO_PKG_VERSION"),
        "mode": app.config.mode,
        "ldap": app.directory.is_some(),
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
        password: Option<String>,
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
        // Whoever has a second factor was asked for it before this.
        let factor = account.user.totp;
        let proof = Proof { password, factor };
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
            s.session_create(&hash, &user, &proof, now(), e)
        })
        .await?;
        let mut r = (status, Json(body)).into_response();
        let h = r.headers_mut();
        h.append(
            header::SET_COOKIE,
            self.cookie(self.session_cookie_name(), &token, SESSION_MAX),
        );
        h.append(header::SET_COOKIE, self.device_cookie(&login, factor));
        Ok(r)
    }

    fn device_cookie(&self, login: &str, factor: bool) -> HeaderValue {
        let token = self.device_token(login, crypto::random(), factor);
        self.cookie(self.device_cookie_name(), &token, 365 * 86_400)
    }

    /// `factor`: the browser has also shown a code of the second factor.
    fn device_mac(&self, login: &str, nonce: &[u8; 16], factor: bool) -> blake3::Hash {
        let mut h = blake3::Hasher::new_keyed(&self.store.server_secret());
        h.update(if factor { b"factor" } else { b"device" });
        h.update(nonce).update(login.as_bytes());
        h.finalize()
    }

    fn device_token(&self, login: &str, nonce: [u8; 16], factor: bool) -> String {
        let mac = self.device_mac(login, &nonce, factor);
        format!("{}{mac}", crypto::hex(&nonce))
    }

    /// Who to blame for a failed sign-in: this browser when it has signed in
    /// to the account before, else its address. Also whether the browser has
    /// shown a code then.
    fn guesser(&self, login: &str, ip: Ip, headers: &HeaderMap) -> (Guesser, bool) {
        let device = cookie(headers, self.device_cookie_name()).and_then(|v| {
            let (nonce, mac) = v.split_at_checked(32)?;
            let n = blake3::Hash::from_hex(format!("{nonce}{nonce}")).ok()?;
            let nonce: [u8; 16] = n.as_bytes()[..16].try_into().ok()?;
            let mac = blake3::Hash::from_hex(mac).ok()?;
            // Comparing `blake3::Hash` takes constant time.
            [true, false]
                .into_iter()
                .find(|f| mac == self.device_mac(login, &nonce, *f))
                .map(|f| (nonce, f))
        });
        match device {
            Some((n, factor)) => (Guesser::Device(n), factor),
            None => (Guesser::Ip(crate::net::ip_bucket(ip.0)), false),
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
#[serde(deny_unknown_fields)]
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
        return Err(StoreError::AlreadyConfigured.into());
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
    let account = Account {
        first_org: true,
        ..account
    };
    app.start_session(account, None, ip, &headers, "login", StatusCode::CREATED)
        .await
}

/// Checks the input for a new organization with its owner.
pub fn new_account(org: &str, owner_login: &str, name: &str) -> ApiResult<Account> {
    Ok(Account {
        org: Org {
            id: new_id(),
            name: text(org, "the organization name", 120)?,
        },
        first_org: false,
        user: User {
            id: new_id(),
            login: login(owner_login).ok_or_else(bad_login)?,
            name: text(name, "the name", 120)?,
            role: Role::Owner,
            disabled: false,
            created: now(),
            last_login: None,
            totp: false,
            origin: Origin::Local,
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
#[serde(deny_unknown_fields)]
pub struct Login {
    login: String,
    password: Zeroizing<String>,
    /// A code of the application or a recovery code.
    #[serde(default)]
    totp: Option<Zeroizing<String>>,
}

/// With a directory in play a refusal takes at least this long, so that the
/// time does not tell a local account from one there or from none.
const DIRECTORY_REFUSAL: Duration = Duration::from_millis(1000);

impl App {
    /// The account when the password is right, with the hash it was compared
    /// with if that was done here. `None` for every other reason,
    /// with the account it was about, if any.
    async fn check_password(
        &self,
        name: &str,
        password: Zeroizing<String>,
        ip: Ip,
    ) -> ApiResult<Result<(Account, Option<String>), Option<Account>>> {
        let n = name.to_owned();
        let found = self.db(move |s| s.account_by_login(&n)).await?;
        let (account, hash) = found.unzip();
        let local = account
            .as_ref()
            .is_some_and(|a| a.user.origin == Origin::Local);
        let hash = hash.filter(|_| local);
        if password.chars().count() > crypto::MAX_PASSWORD {
            return Ok(Err(account));
        }
        let (p, checked) = (password.clone(), hash.clone());
        // Always: the time must not tell whether the login exists.
        let ok = self
            .hashing(move || crypto::verify_password(hash.as_deref(), &p))
            .await?;
        // A local account is never opened by the directory, whoever has the
        // same login there.
        if local || account.as_ref().is_some_and(|a| a.user.disabled) {
            return Ok(match account {
                Some(a) if ok && !a.user.disabled => Ok((a, checked)),
                a => Err(a),
            });
        }
        let Some(directory) = &self.directory else {
            return Ok(Err(account));
        };
        let who = match directory.sign_in(name, password).await {
            Ok(w) => w,
            Err(e) => {
                if let Failure::Unavailable(why) = e {
                    self.metrics.directory_errors.fetch_add(1, Relaxed);
                    tracing::error!(why, "the directory cannot be used");
                }
                return Ok(Err(account));
            }
        };
        let org = directory.organization().map(str::to_owned);
        let store = self.store.clone();
        let out = tokio::task::spawn_blocking(move || {
            store.directory_sign_in(org.as_deref(), &who, ip.0.to_string())
        })
        .await
        .map_err(ApiError::internal)?;
        self.cache.clear();
        match out {
            Ok(a) if !a.user.disabled => Ok(Ok((a, None))),
            Ok(a) => Ok(Err(Some(a))),
            Err(StoreError::LoginTaken) => {
                tracing::warn!("a login of the directory belongs to another account here");
                Ok(Err(account))
            }
            Err(StoreError::NotFound) => {
                tracing::error!("the organization for people from the directory does not exist");
                Ok(Err(account))
            }
            Err(e) => Err(e.into()),
        }
    }

    async fn login_failed(
        &self,
        account: Option<&Account>,
        ip: Ip,
        details: Value,
    ) -> ApiResult<()> {
        self.metrics.login_failures.fetch_add(1, Relaxed);
        // The typed login is not recorded: people type passwords there.
        let mut e = Principal::Anonymous
            .event("login.failure", ip)
            .details(details);
        if let Some(a) = account {
            e.org = Some(a.org.id.clone());
            e.target = Some(a.user.id.clone());
        }
        self.db(move |s| s.audit(e)).await
    }

    /// Checks the second factor. Only somebody who knows the password gets
    /// here, so slowing down the account itself locks out nobody else.
    async fn check_code(&self, a: &Account, code: &str, known: bool, ip: Ip) -> ApiResult<bool> {
        // Six digits are few: guessing from many addresses is counted too.
        // A browser that has shown a code before is not slowed down by others.
        // The password alone is not enough: whoever stole it may have signed
        // in from many browsers before the factor was turned on.
        let mut id = [0; 16];
        id.copy_from_slice(&token_hash(&a.user.id)[..16]);
        let account = Guesser::Code(id);
        if !known {
            self.attempt(&account)?;
        }
        let Some(code) = Code::parse(code) else {
            return Ok(false);
        };
        let mut e = Principal::Anonymous
            .event("totp.recovery", ip)
            .target(&a.user.id);
        e.org = Some(a.org.id.clone());
        let (org, user) = (a.org.id.clone(), a.user.id.clone());
        let ok = self.db(move |s| s.totp_use(&org, &user, &code, e)).await?;
        if ok && !known {
            self.guesses.success(&account);
        }
        Ok(ok)
    }
}

pub async fn sign_in(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    headers: HeaderMap,
    Body(b): Body<Login>,
) -> ApiResult<Response> {
    let start = tokio::time::Instant::now();
    // A malformed login goes the same way as an unknown one.
    let name = login(&b.login).unwrap_or_default();
    let (g, known) = app.guesser(&name, ip, &headers);
    app.attempt(&g)?;
    let (account, checked) = match app.check_password(&name, b.password, ip).await? {
        Ok(a) => a,
        Err(a) => {
            app.login_failed(a.as_ref(), ip, json!({})).await?;
            if app.directory.is_some() {
                tokio::time::sleep_until(start + DIRECTORY_REFUSAL).await;
            }
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "wrong login or password",
            ));
        }
    };
    if account.user.totp {
        let refuse = |code, message| ApiError::new(StatusCode::UNAUTHORIZED, code, message);
        let Some(code) = b.totp.filter(|c| !c.trim().is_empty()) else {
            app.guesses.success(&g);
            return Err(refuse("totp_required", "send the one-time code as well"));
        };
        if !app.check_code(&account, &code, known, ip).await? {
            app.login_failed(Some(&account), ip, json!({ "factor": "totp" }))
                .await?;
            return Err(refuse("totp_invalid", "the code is wrong or was used"));
        }
    }
    app.guesses.success(&g);
    app.start_session(account, checked, ip, &headers, "login", StatusCode::OK)
        .await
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

fn wrong_password() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "wrong_password",
        "the current password is wrong",
    )
}

/// 400 and not 401: the session is fine.
fn wrong_code() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "totp_invalid",
        "the code is wrong or was used",
    )
}

/// A stolen session must not become a way to guess the password or a code.
fn session_guesser(session: &[u8; 32]) -> Guesser {
    let mut id = [0; 16];
    id.copy_from_slice(&session[..16]);
    Guesser::Device(id)
}

impl App {
    /// Asks somebody who is signed in for their own password once more.
    pub async fn confirm(&self, p: &Principal, password: Zeroizing<String>) -> ApiResult<()> {
        let (account, session) = p.session()?;
        let g = session_guesser(session);
        self.attempt(&g)?;
        self.own_password(account, password).await?;
        self.guesses.success(&g);
        Ok(())
    }

    /// Whether this is the password of a person who is signed in. The caller
    /// has reserved an attempt.
    async fn own_password(&self, a: &Account, password: Zeroizing<String>) -> ApiResult<()> {
        let ok = match a.user.origin {
            Origin::Local => {
                let name = a.user.login.clone();
                let hash = self
                    .db(move |s| s.account_by_login(&name))
                    .await?
                    .map(|(_, h)| h);
                self.hashing(move || crypto::verify_password(hash.as_deref(), &password))
                    .await?
            }
            Origin::Ldap => {
                let unavailable = || {
                    ApiError::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "directory_unavailable",
                        "the directory of the organization does not answer",
                    )
                    .retry(30)
                };
                let d = self.directory.as_ref().ok_or_else(unavailable)?;
                match d.sign_in(&a.user.login, password).await {
                    Ok(_) => true,
                    Err(Failure::Refused) => false,
                    Err(Failure::Unavailable(why)) => {
                        self.metrics.directory_errors.fetch_add(1, Relaxed);
                        tracing::error!(why, "the directory cannot be used");
                        return Err(unavailable());
                    }
                }
            }
        };
        if ok { Ok(()) } else { Err(wrong_password()) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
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
    let (account, session) = p.session()?;
    if account.user.origin == Origin::Ldap {
        return Err(StoreError::Directory.into());
    }
    let g = session_guesser(session);
    app.attempt(&g)?;
    app.own_password(account, b.current).await?;
    app.guesses.success(&g);
    let hash = app.hash_password(&account.user.login, b.new).await?;
    let (org, user, keep) = (account.org.id.clone(), account.user.id.clone(), *session);
    let e = p.event("password.change", ip).target(&user);
    app.db_auth(move |s| s.password_change(&org, &user, &hash, &keep, e))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotpBegin {
    password: Zeroizing<String>,
}

/// Gives a new secret; nothing changes until a code confirms it.
pub async fn totp_begin(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Body(b): Body<TotpBegin>,
) -> ApiResult<Json<Value>> {
    let (account, session) = p.session()?;
    if account.user.totp {
        return Err(StoreError::TotpEnabled.into());
    }
    let g = session_guesser(session);
    app.attempt(&g)?;
    app.own_password(account, b.password).await?;
    app.guesses.success(&g);
    let secret = totp::new_secret();
    let body = json!({
        "secret": totp::base32(&*secret),
        "uri": totp::uri(&account.user.login, &*secret),
    });
    let (org, user) = (account.org.id.clone(), account.user.id.clone());
    app.db(move |s| s.totp_begin(&org, &user, &*secret)).await?;
    Ok(Json(body))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotpConfirm {
    code: Zeroizing<String>,
}

pub async fn totp_confirm(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<TotpConfirm>,
) -> ApiResult<Response> {
    let (account, session) = p.session()?;
    let g = session_guesser(session);
    app.attempt(&g)?;
    let code = Code::parse(&b.code).ok_or_else(wrong_code)?;
    let codes: Vec<String> = (0..totp::RECOVERY_CODES)
        .map(|_| totp::new_recovery_code())
        .collect();
    let (org, user, keep) = (account.org.id.clone(), account.user.id.clone(), *session);
    let e = p.event("totp.enable", ip).target(&user);
    let c = codes.clone();
    let ok = app
        .db_auth(move |s| s.totp_confirm(&org, &user, &code, &c, &keep, e))
        .await?;
    if !ok {
        return Err(wrong_code());
    }
    app.guesses.success(&g);
    // This browser has just shown a code.
    let device = [(
        header::SET_COOKIE,
        app.device_cookie(&account.user.login, true),
    )];
    Ok((device, Json(json!({ "recovery_codes": codes }))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotpDisable {
    password: Zeroizing<String>,
    code: Zeroizing<String>,
}

pub async fn totp_disable(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<TotpDisable>,
) -> ApiResult<StatusCode> {
    let (account, session) = p.session()?;
    if !account.user.totp {
        return Err(StoreError::TotpDisabled.into());
    }
    let g = session_guesser(session);
    app.attempt(&g)?;
    app.own_password(account, b.password).await?;
    let code = Code::parse(&b.code).ok_or_else(wrong_code)?;
    let (org, user, keep) = (account.org.id.clone(), account.user.id.clone(), *session);
    let e = p.event("totp.disable", ip).target(&user);
    let ok = app
        .db_auth(move |s| s.totp_disable(&org, &user, &code, &keep, e))
        .await?;
    if !ok {
        return Err(wrong_code());
    }
    app.guesses.success(&g);
    Ok(StatusCode::NO_CONTENT)
}

impl App {
    /// `heard` is when the directory answered last.
    pub(crate) async fn recheck_people(
        &self,
        directory: &Arc<crate::ldap::Directory>,
        heard: &mut std::time::Instant,
    ) -> ApiResult<()> {
        let people = self.db(|s| s.directory_sessions()).await?;
        if people.is_empty() {
            *heard = std::time::Instant::now();
            return Ok(());
        }
        let ask = people
            .iter()
            .map(|(_, u, id)| (u.login.clone(), id.clone()))
            .collect();
        let roles = match directory.roles_now(ask).await {
            Ok(r) => {
                *heard = std::time::Instant::now();
                r
            }
            Err(e) => {
                self.metrics.directory_errors.fetch_add(1, Relaxed);
                let Failure::Unavailable(why) = e else {
                    return Ok(());
                };
                tracing::error!(why, "the directory cannot be used");
                if heard.elapsed() < directory.stale_after() {
                    return Ok(());
                }
                // Nobody knows who was dismissed meanwhile.
                vec![None; people.len()]
            }
        };
        for ((org, user, _), role) in people.into_iter().zip(roles) {
            if role != Some(user.role) {
                self.db_auth(move |s| s.directory_change(&org, &user.id, role))
                    .await?;
            }
        }
        Ok(())
    }
}
