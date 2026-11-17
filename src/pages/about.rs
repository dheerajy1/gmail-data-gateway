use std::sync::LazyLock;

use axum::{Router, response::Html, routing::get};

use super::render::render_with_props;
use crate::components::about::{About, AboutProps};

// Text shown on the About page
const ABOUT_DESCRIPTION: &str = "Gmail data gateway API is a backend built with Rust, Axum and Dioxus server-side rendering. It extracts Gmail messages and publishes them to Kafka, with every page rendered on the server and styled with Tailwind.";

// The About page never changes, so it is rendered once on the first request and reused
static ABOUT_HTML: LazyLock<String> = LazyLock::new(|| {
    render_with_props(
        About,
        AboutProps {
            title: "About | Gmail data gateway API",
            heading: "About",
            description: ABOUT_DESCRIPTION,
        },
    )
    .0
});

// Routes of the About page
pub fn router() -> Router {
    Router::new().route("/about", get(about))
}

// GET /about, the cached page is lent to the response, so nothing is rendered or copied per request
async fn about() -> Html<&'static str> {
    Html(ABOUT_HTML.as_str())
}
