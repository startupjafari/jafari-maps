//! HTTP handlers. Access is checked before them by [`crate::auth::guard`].

pub mod account;
pub mod analytics;
pub mod answer;
pub mod around;
pub mod arrivals;
pub mod assistant;
pub mod briefs;
pub mod catalog;
pub mod channels;
pub mod data_center;
pub mod desk;
pub mod duty;
pub mod embed;
pub mod events;
pub mod fields;
pub mod geo;
pub mod ground;
pub mod hub;
pub mod know;
pub mod live;
pub mod manage;
pub mod personal;
pub mod planets;
pub mod reach;
pub mod sites;
pub mod sources;
pub mod statistics;
pub mod system;
pub mod tracks;
pub mod updates;
pub mod voice;
pub mod world;

use crate::error::{ApiError, ApiResult};
use crate::store::StoreError;
use axum::http::StatusCode;

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        let conflict = |code, message| Self::new(StatusCode::CONFLICT, code, message);
        match e {
            StoreError::NotFound => Self::not_found(),
            StoreError::Forbidden => Self::forbidden(),
            StoreError::LoginTaken => conflict("login_taken", "this login is in use"),
            StoreError::LastOwner => {
                conflict("last_owner", "an organization needs an active owner")
            }
            StoreError::Quota => {
                conflict("quota_exceeded", "the limit of stored objects is reached")
            }
            StoreError::AlreadyConfigured => conflict(
                "already_configured",
                "the server already has an organization",
            ),
            StoreError::UnknownUser => Self::bad_request("the access names an unknown user"),
            StoreError::Directory => conflict(
                "managed_by_directory",
                "the directory of the organization keeps this",
            ),
            StoreError::TotpEnabled => conflict("totp_enabled", "the second factor is on already"),
            StoreError::TotpDisabled => conflict("totp_disabled", "the second factor is off"),
            StoreError::Other(e) => Self::internal(format!("{e:#}")),
        }
    }
}

/// RFC 3339 in UTC.
pub fn time(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .unwrap_or_default()
        .to_string()
}

/// A trimmed one-line text of 1 to `max` characters.
pub fn text(s: &str, what: &str, max: usize) -> ApiResult<String> {
    let s = s.trim();
    let n = s.chars().count();
    if n == 0 || n > max || s.chars().any(char::is_control) {
        return Err(ApiError::bad_request(format!(
            "{what} must have 1 to {max} printable characters"
        )));
    }
    Ok(s.to_owned())
}

/// Logins are compared in lower case.
pub fn login(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_lowercase();
    let ok = (2..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._@+-".contains(&b));
    ok.then_some(s)
}

pub fn bad_login() -> ApiError {
    ApiError::bad_request("the login must have 2 to 64 characters: a-z 0-9 . _ @ + -")
}

/// Distinguishes a missing field from an explicit `null`.
pub fn nullable<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}
