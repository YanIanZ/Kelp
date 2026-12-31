//! Containers for every kind of item storage. All changes go through an
//! [`InventoryTransaction`], which works on private copies. Nothing is visible
//! until [`Containers::commit`] swaps all touched containers in at once.
mod container;
mod kennels;
mod looks;
mod transaction;
pub use container::{Container, ContainerKind, ItemMeta, ItemStack, SlotFilter};
pub use kennels::{Kennel, Kennels};
pub use looks::{Colors, Looks, Outfit};
pub use transaction::{Containers, InventoryTransaction};
