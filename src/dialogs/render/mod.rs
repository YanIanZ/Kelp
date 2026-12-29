//! Renderers. Each one either draws a component, substitutes the fallback
//! documented on the renderer, or returns an error. None drops content silently.
mod html;
mod native;
mod text;
use super::Dialog;
use crate::base::ComfortResult;
pub use html::HtmlRenderer;
pub use native::{native_issues, parse_response, NativeRenderer};
pub use text::TextRenderer;

pub trait Renderer {
    /// `token` comes from [`super::DialogSessions::current`].
    fn render(&self, dialog: &Dialog, token: &str) -> ComfortResult<String>;
}

/// Structured output for tools and snapshot tests.
pub struct JsonRenderer;
impl Renderer for JsonRenderer {
    fn render(&self, dialog: &Dialog, _token: &str) -> ComfortResult<String> {
        serde_json::to_string_pretty(dialog)
            .map_err(|e| crate::base::ComfortError::internal(e.to_string()))
    }
}
