use crate::api_types::{ApiError, ApiErrorCode, ApiErrorDetail};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

impl ApiError {
    pub fn new(code: ApiErrorCode, message: &str, field: Option<&str>) -> Self {
        Self {
            error: ApiErrorDetail {
                code,
                message: message.into(),
                field: field.map(str::to_owned),
            },
        }
    }

    pub fn validation(field: Option<&str>) -> Self {
        Self::new(ApiErrorCode::ValidationFailed, "Invalid request", field)
    }

    pub fn status(&self) -> StatusCode {
        // map api codes to response status
        match self.error.code {
            ApiErrorCode::ValidationFailed => StatusCode::BAD_REQUEST,
            ApiErrorCode::Unauthenticated | ApiErrorCode::InvalidCredentials => {
                StatusCode::UNAUTHORIZED
            }
            ApiErrorCode::NotFound => StatusCode::NOT_FOUND,
            ApiErrorCode::UsernameTaken
            | ApiErrorCode::GameEnded
            | ApiErrorCode::MatchFull
            | ApiErrorCode::AlreadyInMatch
            | ApiErrorCode::NotYourTurn
            | ApiErrorCode::StaleTurn
            | ApiErrorCode::TurnTaken
            | ApiErrorCode::ReportResolved => StatusCode::CONFLICT,
            ApiErrorCode::Forbidden => StatusCode::FORBIDDEN,
            ApiErrorCode::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ApiErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn internal() -> Self {
        // keep internal details out of api responses
        Self::new(ApiErrorCode::Internal, "Internal server error", None)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status(), Json(self)).into_response()
    }
}

impl From<authentication::AccountError> for ApiError {
    fn from(error: authentication::AccountError) -> Self {
        use authentication::AccountError;
        // i want auth errors to keep the agreed api codes
        match error {
            AccountError::InvalidUsername => Self::validation(Some("username")),
            AccountError::InvalidPassword => Self::validation(Some("password")),
            AccountError::UsernameTaken => Self::new(
                ApiErrorCode::UsernameTaken,
                "Username is taken",
                Some("username"),
            ),
            AccountError::InvalidCredentials => Self::new(
                ApiErrorCode::InvalidCredentials,
                "Invalid username or password",
                None,
            ),
            AccountError::SessionInvalid => Self::new(
                ApiErrorCode::Unauthenticated,
                "Authentication required",
                None,
            ),
            AccountError::Internal => Self::internal(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_account_errors_to_public_responses() {
        use authentication::AccountError;
        for (error, status, code, field) in [
            (
                AccountError::InvalidUsername,
                400,
                "VALIDATION_FAILED",
                Some("username"),
            ),
            (
                AccountError::InvalidPassword,
                400,
                "VALIDATION_FAILED",
                Some("password"),
            ),
            (
                AccountError::UsernameTaken,
                409,
                "USERNAME_TAKEN",
                Some("username"),
            ),
            (
                AccountError::InvalidCredentials,
                401,
                "INVALID_CREDENTIALS",
                None,
            ),
            (AccountError::SessionInvalid, 401, "UNAUTHENTICATED", None),
            (AccountError::Internal, 500, "INTERNAL", None),
        ] {
            let response = ApiError::from(error);
            assert_eq!(response.status().as_u16(), status);
            let value = serde_json::to_value(response).unwrap();
            assert_eq!(value["error"]["code"], code);
            assert_eq!(
                value["error"]["field"],
                serde_json::to_value(field).unwrap()
            );
        }
    }

    #[test]
    fn maps_all_error_codes() {
        for (code, expected) in [
            (ApiErrorCode::ValidationFailed, 400),
            (ApiErrorCode::Unauthenticated, 401),
            (ApiErrorCode::InvalidCredentials, 401),
            (ApiErrorCode::NotFound, 404),
            (ApiErrorCode::UsernameTaken, 409),
            (ApiErrorCode::GameEnded, 409),
            (ApiErrorCode::TurnTaken, 409),
            (ApiErrorCode::ReportResolved, 409),
            (ApiErrorCode::Forbidden, 403),
            (ApiErrorCode::UnsupportedMediaType, 415),
            (ApiErrorCode::Internal, 500),
        ] {
            assert_eq!(
                ApiError::new(code, "Test error", None).status().as_u16(),
                expected
            );
        }
    }

    #[test]
    fn keeps_error_fields_present() {
        let value = serde_json::to_value(ApiError::internal()).unwrap();
        assert_eq!(value["error"]["code"], "INTERNAL");
        assert_eq!(value["error"]["message"], "Internal server error");
        assert!(value["error"].get("field").unwrap().is_null());
        for field in ["username", "password", "q"] {
            let value = serde_json::to_value(ApiError::validation(Some(field))).unwrap();
            assert_eq!(value["error"]["field"], field);
        }
    }
}
