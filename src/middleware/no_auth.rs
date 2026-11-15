use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, request::Parts},
};
use validator::Validate;

use crate::{
    config::env::env,
    errors::{
        api_error::ApiError,
        catalog::{bad_request, unauthorized},
    },
    schemas::auth::{CLIENT_ID_HEADER, CLIENT_SECRET_HEADER, NoAuthHeaders},
    security::secrets_match,
};

// True when the headers carry the configured client id and secret, compared in constant time (D35)
fn credentials_match(headers: &NoAuthHeaders<'_>) -> bool {
    let env = env();

    // Both values are always compared, so the time does not show which one was wrong
    let id_matches = secrets_match(headers.client_id, &env.client_id);
    let secret_matches = secrets_match(headers.client_secret, &env.client_secret);

    id_matches && secret_matches
}

// Checks the client id and secret headers, the one copy of the rule for the extractor and the gate (S8)
pub fn check_client_headers(headers: &HeaderMap) -> Result<(), ApiError> {
    let client_id = headers.get(CLIENT_ID_HEADER);
    let client_secret = headers.get(CLIENT_SECRET_HEADER);

    // Missing headers return 401
    let (Some(client_id), Some(client_secret)) = (client_id, client_secret) else {
        return Err(ApiError::from_entry(unauthorized::MISSING_AUTH_HEADERS));
    };

    // Header values that are not readable text return 400
    let (Ok(client_id), Ok(client_secret)) = (client_id.to_str(), client_secret.to_str()) else {
        return Err(ApiError::from_entry(bad_request::INVALID_HEADER_VALUES));
    };

    let headers = NoAuthHeaders::new(client_id, client_secret);

    // Present but empty or too long returns 400
    if headers.validate().is_err() {
        return Err(ApiError::from_entry(bad_request::INVALID_HEADER_VALUES));
    }

    // Present but not matching the configured credentials returns 400
    if !credentials_match(&headers) {
        return Err(ApiError::from_entry(bad_request::INVALID_HEADER_VALUES));
    }

    Ok(())
}

// Extractor for client-header endpoints, a handler that takes it only runs with valid client credentials
// It is an empty marker, no handler reads the credentials after the check
pub struct NoAuth;

impl<S> FromRequestParts<S> for NoAuth
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        check_client_headers(&parts.headers)?;

        Ok(Self)
    }
}
