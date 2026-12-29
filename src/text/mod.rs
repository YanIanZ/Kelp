//! Text composition, formatting and localization. Text is held as styled spans
//! and markup exists only in renderer output, so user input cannot style itself.
pub mod format;
pub mod locale;
pub mod rich;
pub mod template;
pub mod validate;

pub use locale::{Language, Localization};
pub use rich::{escape_native, Align, Rgba, RichText, TextColor, TextStyle};
pub use template::{TextTemplate, Vars};
pub use validate::{normalize, sanitize, truncate, wrap, TextRules};
