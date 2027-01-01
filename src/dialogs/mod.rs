//! Declarative dialogs. A [`Dialog`] describes what to show, a renderer turns it
//! into client data, and [`DialogSessions`] owns all state between a dialog
//! being shown and its answer being accepted.
//!
//! ```
//! use kelp_server::dialogs::{Dialog, render::{Renderer, TextRenderer}};
//! let dialog = Dialog::new("example")
//!     .title("Example")
//!     .text("Example description")
//!     .divider()
//!     .input("name", "Name")
//!     .button("confirm", "Confirm")
//!     .close_button("Close")
//!     .build()?;
//! assert!(TextRenderer.render(&dialog, "preview")?.contains("[Confirm]"));
//! # Ok::<(), kelp_server::base::ComfortError>(())
//! ```
pub mod builder;
pub mod component;
pub mod registry;
pub mod render;
pub mod response;
pub mod router;
mod rules;
pub mod session;
pub mod templates;
mod validate;

pub use builder::DialogBuilder;
pub use component::{
    Button, ButtonKind, Choice, ChoiceStyle, Component, Dialog, DialogTheme, Input, InputKind,
    NoticeKind, Tab, Tone,
};
pub use registry::DialogRegistry;
pub use response::{complete_pick, DialogResponse, FieldErrors, Value, Values};
pub use router::{DialogRouter, Next};
pub use rules::Rule;
pub use session::{DialogSessions, Outcome, Rejection, Submission};
