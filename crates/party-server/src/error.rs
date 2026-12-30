use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

pub(crate) struct Error(pub StatusCode, pub &'static str, pub &'static str);

impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

impl Error {
    pub(crate) const AUTH: Self = Self(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "A valid membership token is required.",
    );
    pub(crate) const ORIGIN: Self = Self(
        StatusCode::FORBIDDEN,
        "origin_not_allowed",
        "Origin not allowed.",
    );
    pub(crate) const MISSING: Self = Self(
        StatusCode::NOT_FOUND,
        "no_such_party",
        "No party with that code.",
    );
    pub(crate) const LIMIT: Self = Self(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        "Please slow down.",
    );
    pub(crate) fn invalid(key: &'static str) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, key, "Invalid request.")
    }
    pub(crate) fn frame(&self) -> Value {
        json!({"type":"error","status":self.0.as_u16(),"error":self.1,"message":self.2})
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1,"message":self.2}))).into_response()
    }
}
