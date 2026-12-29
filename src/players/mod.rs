//! Player state and the registry of connected players.
mod player;
mod registry;
pub use player::{Appearance, Location, Player, PlayerSettings, PlayerSnapshot, Progression};
pub use registry::{PlayerManager, PlayerState};
