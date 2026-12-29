//! Declarative commands with typed arguments.
//!
//! ```
//! use kelp_server::commands::*;
//! let mut commands: Commands<u32> = Commands::new(256);
//! commands.register(
//!     Command::new("wave", "Wave several times")
//!         .argument(Argument::integer("times", 1, 5).default("1"))
//!         .run(|count: &mut u32, call| {
//!             *count += call.integer("times")? as u32;
//!             Ok("You wave.".into())
//!         }),
//! )?;
//! let mut count = 0;
//! let env = Environment { directory: &NoDirectory, authorize: &|_, _| true, now: 0 };
//! commands.execute(&mut count, &env, Actor::Console, "/wave 3")?;
//! assert_eq!(count, 3);
//! # Ok::<(), kelp_server::base::ComfortError>(())
//! ```
mod definition;
mod parse;
mod registry;
pub use definition::{Argument, ArgumentKind, Command};
pub use parse::{tokenize, Call, Directory, NoDirectory, Value};
pub use registry::{Actor, CommandAudit, Commands, Environment};
