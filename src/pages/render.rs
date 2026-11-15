use axum::response::Html;
use dioxus::prelude::*;

// Renders a component without props into a full html document
pub fn render(app: fn() -> Element) -> Html<String> {
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    render_document(&dom)
}

// Renders a component with props into a full html document
pub fn render_with_props<P: Clone + 'static>(app: fn(P) -> Element, props: P) -> Html<String> {
    let mut dom = VirtualDom::new_with_props(app, props);
    dom.rebuild_in_place();
    render_document(&dom)
}

// Writes the doctype, the html tag and the page into one String, so the page is built once and never copied
fn render_document(dom: &VirtualDom) -> Html<String> {
    let mut html = String::from("<!DOCTYPE html><html lang=\"en\">");

    // Writing into a String cannot fail, so a failure here is a bug (S7)
    dioxus_ssr::Renderer::new()
        .render_to(&mut html, dom)
        .expect("writing the page into a String cannot fail");

    html.push_str("</html>");

    Html(html)
}
