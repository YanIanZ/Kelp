//! Core utilities shared by every Kelp subsystem.
//!
//! Errors are Comfort's [`ComfortError`], whose stable [`ErrorKind`] already
//! covers domain failures. Kelp does not define a parallel error hierarchy.
pub mod config;
pub mod geometry;
pub mod ids;
pub mod num;
pub mod page;
pub mod random;
pub mod ring;
pub mod schema;
pub mod time;

pub use comfort::prelude::{ComfortError, ComfortResult, ErrorKind};
pub use geometry::{Dimensions, Direction, TilePos, TileRect, Vec2};
pub use ids::*;
pub use random::{GameRng, Probability, Seed, WeightedTable};
pub use ring::Ring;
pub use time::{Clock, Cooldowns, ManualClock, RateLimiter, SystemClock};
