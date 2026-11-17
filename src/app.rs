use axum::{Router, http::header, middleware, response::IntoResponse, routing::get};
use tower_http::catch_panic::CatchPanicLayer;

use crate::{
    errors::{fallback, panic::handle_panic},
    features::v1,
    middleware::{cors::cors_layer, server_gate::server_gate},
    openapi, pages,
};

// Lets browsers and the CDN reuse a static file for one hour without asking again
// The urls have no content hash, so a longer time or immutable would keep an old file after a deploy
const STATIC_CACHE_CONTROL: &str = "public, max-age=3600";

// Serves the precompiled Tailwind stylesheet embedded in the binary
async fn global_css() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, STATIC_CACHE_CONTROL),
        ],
        include_str!("../public/global.css"),
    )
}

// Serves the logo image embedded in the binary
async fn logo() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, STATIC_CACHE_CONTROL),
        ],
        include_bytes!("../public/logo.png").as_slice(),
    )
}

// Serves the favicon embedded in the binary
async fn favicon() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "image/x-icon"),
            (header::CACHE_CONTROL, STATIC_CACHE_CONTROL),
        ],
        include_bytes!("../public/favicon.ico").as_slice(),
    )
}

// Full application router, shared by main and the tests
pub fn router() -> Router {
    // API, page and docs routes behind the gate (the gate itself lets /login through), route_layer only wraps matched routes so 404 stays ungated
    let protected = Router::new()
        .merge(v1::router())
        .merge(pages::router())
        .merge(openapi::router())
        .route_layer(middleware::from_fn(server_gate));

    Router::new()
        .route("/global.css", get(global_css))
        .route("/logo.png", get(logo))
        .route("/favicon.ico", get(favicon))
        .merge(protected)
        // Unknown paths return the global 404 error shape
        .fallback(fallback::not_found)
        // Known paths with a wrong method return the global 405 error shape
        .method_not_allowed_fallback(fallback::method_not_allowed)
        // A panic in any handler becomes the global 500 error shape
        .layer(CatchPanicLayer::custom(handle_panic))
        // Outermost layer, answers preflight requests before the gate and adds CORS headers to every response
        .layer(cors_layer())
}
