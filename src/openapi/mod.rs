pub mod errors;

use std::sync::LazyLock;

use axum::{Router, http::header, response::IntoResponse, routing::get};
use utoipa::OpenApi;
use utoipa_scalar::{Scalar, Servable};

use self::errors::ErrorExamples;

use crate::{
    features::v1::{
        auth::handler as auth, extract_mails::handler as extract, health::handler as health,
    },
    schemas::response::ErrorResponse,
};

// Title shown on the docs page and in the spec (SPEC section 4.1)
const TITLE: &str = "Gmail data gateway API";

// The OpenAPI document, routes are listed in paths and error examples are added by ErrorExamples
#[derive(OpenApi)]
#[openapi(
    info(title = "Gmail data gateway API", version = "v1"),
    paths(auth::login, extract::extract_mails, health::health),
    components(schemas(ErrorResponse)),
    modifiers(&ErrorExamples)
)]
pub struct ApiDoc;

// The spec as JSON text, built on the first request and kept, because the spec never changes
static SPEC_JSON: LazyLock<String> = LazyLock::new(|| {
    // A spec that cannot be turned into JSON is a bug in our own code (S7)
    ApiDoc::openapi()
        .to_json()
        .expect("the OpenAPI spec must serialize to JSON")
});

// GET /openapi/json returns the raw OpenAPI spec
async fn spec() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/json")],
        SPEC_JSON.as_str(),
    )
}

// Routes of the docs, GET /openapi serves the Scalar UI and GET /openapi/json the spec
pub fn router() -> Router {
    Router::new()
        .route("/openapi/json", get(spec))
        .merge(Scalar::with_url("/openapi", ApiDoc::openapi()).title(TITLE))
}
