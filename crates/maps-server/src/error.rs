//! The error every handler returns.

use axum::Json;
use axum::extract::rejection::{BytesRejection, JsonRejection, PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Every pair of an HTTP status and a code that a client may meet. It is a
/// part of the API: tests compare it with `docs/API.md` and
/// `docs/openapi.yaml`, and nothing else can be sent.
pub const CODES: &[(u16, &[&str])] = &[
    (
        400,
        &[
            "bad_request",
            "bad_bearing",
            "bad_vehicle",
            "bad_minutes",
            "too_wide",
            "bad_area",
            "invalid_password",
            "wrong_password",
            "totp_invalid",
            "invalid_layer",
            "invalid_source",
            "secret_in_source",
            "invalid_file",
            "bad_key",
            "bad_point",
        ],
    ),
    (
        401,
        &[
            "unauthorized",
            "invalid_credentials",
            "totp_required",
            "totp_invalid",
            "invalid_setup_token",
        ],
    ),
    (
        403,
        &[
            "forbidden",
            "csrf",
            "origin_not_allowed",
            "scope_missing",
            "data_locked",
            "skill_closed",
        ],
    ),
    (
        404,
        &[
            "not_found",
            "unknown_dataset",
            "unknown_version",
            "no_search_data",
            "no_routing_data",
            "no_terrain_data",
            "outside_coverage",
            "point_too_far",
            "no_route",
            "no_profile",
            "no_border_route",
        ],
    ),
    (405, &["method_not_allowed"]),
    (
        409,
        &[
            "already_configured",
            "login_taken",
            "last_owner",
            "quota_exceeded",
            "managed_by_directory",
            "use_password_change",
            "totp_enabled",
            "totp_disabled",
            "dataset_active",
            "dataset_rejected",
            "in_use",
            "job_state",
            "file_exists",
            "wrong_offset",
            "no_signing_key",
            "no_updates",
            "key_exists",
            "id_taken",
            "older",
            "wrong_base",
            "builtin",
            "busy",
            "too_soon",
            "no_request",
            "air_gapped",
            "needs_key",
            "needs_contact",
            "needs_agreement",
            "unavailable",
            "license_forbids",
            "sources_off",
            "disabled",
            "cancelled",
            "not_package",
            "package_format",
            "package_damaged",
            "bad_signature",
            "platform_too_old",
            "wrong_kind",
            "bad_dataset",
            "no_population_data",
            "no_border",
            "too_many",
            "name_taken",
            "mail_not_allowed",
        ],
    ),
    (413, &["too_large"]),
    (415, &["unsupported_media_type"]),
    (429, &["rate_limited"]),
    (500, &["internal", "data_corrupted"]),
    (
        503,
        &[
            "overloaded",
            "timeout",
            "preparing",
            "not_ready",
            "directory_unavailable",
            "source_unavailable",
            "assistant_unavailable",
            "voice_unavailable",
        ],
    ),
    (507, &["no_space"]),
];

fn known(status: StatusCode, code: &str) -> bool {
    CODES
        .iter()
        .any(|(s, codes)| *s == status.as_u16() && codes.contains(&code))
}

/// `message` must be fixed text: never include what the client sent, because
/// it may hold coordinates, search text or a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub retry_after: Option<u64>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        debug_assert!(known(status, code), "{status} {code} is not in CODES");
        Self {
            status,
            code,
            message: message.into(),
            retry_after: None,
        }
    }

    pub fn retry(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds.max(1));
        self
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "sign in or send a valid API key",
        )
    }

    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "your role does not allow this",
        )
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "no such object")
    }

    pub fn rate_limited(seconds: u64) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many requests",
        )
        .retry(seconds)
    }

    /// Logs the cause; the client learns nothing about it.
    pub fn internal(cause: impl std::fmt::Display) -> Self {
        tracing::error!(%cause, "internal error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal server error",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(serde_json::json!({
            "error": { "code": self.code, "message": self.message }
        }));
        let mut r = (self.status, body).into_response();
        if let Some(s) = self.retry_after {
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(s));
        }
        r
    }
}

// The extractors' own messages quote the input, so they are replaced.
impl From<JsonRejection> for ApiError {
    fn from(e: JsonRejection) -> Self {
        match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "the request body is too large",
            ),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => Self::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "send Content-Type: application/json",
            ),
            _ => Self::bad_request("the JSON body is malformed or has wrong fields"),
        }
    }
}

impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        Self::bad_request("a query parameter is missing or malformed")
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        Self::bad_request("the path is malformed")
    }
}

impl From<BytesRejection> for ApiError {
    fn from(e: BytesRejection) -> Self {
        match e.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "the request body is too large",
            ),
            _ => Self::bad_request("the body did not arrive"),
        }
    }
}

/// The body as it is.
pub struct Raw(pub axum::body::Bytes);

impl<S: Send + Sync> axum::extract::FromRequest<S> for Raw {
    type Rejection = ApiError;

    async fn from_request(r: axum::extract::Request, s: &S) -> ApiResult<Self> {
        Ok(Self(axum::body::Bytes::from_request(r, s).await?))
    }
}

/// `axum::Json`, `Query` and `Path` with our error body.
#[derive(axum::extract::FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct Body<T>(pub T);

#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub struct Query<T>(pub T);

#[derive(axum::extract::FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub struct Path<T>(pub T);
