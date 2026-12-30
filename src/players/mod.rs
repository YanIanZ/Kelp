//! Player state and the registry of connected players.
mod persona;
mod player;
mod registry;
pub use persona::{Persona, Presence, Title};
pub use player::{Appearance, Location, Player, PlayerSettings, PlayerSnapshot, Progression};
pub use registry::{PlayerManager, PlayerState};
