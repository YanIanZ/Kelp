//! Data-driven item definitions.
mod catalog;
mod definition;
pub use catalog::{ItemCatalog, ItemIssue};
pub use definition::{
    BlockProperties, EquipSlot, Growth, ItemBuilder, ItemCategory, ItemDefinition, Rarity,
};
