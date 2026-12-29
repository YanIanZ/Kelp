//! Strongly typed identifiers. Comfort's identifiers are re-exported so that
//! a Kelp ID and an engine ID are always the same type.
use super::{ComfortError, ComfortResult};
pub use comfort::prelude::{
    AccountId, IdempotencyKey, ItemId, PlayerId, SessionId, SlugId, TickNumber, WorldId,
};
use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! numeric_id {
    ($(#[$meta:meta])* $name:ident, $prefix:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "u64", into = "u64")]
        pub struct $name(u64);
        impl $name {
            /// Returns `None` for zero, which is reserved for "absent".
            pub const fn new(raw: u64) -> Option<Self> {
                if raw == 0 { None } else { Some(Self(raw)) }
            }
            pub const fn get(self) -> u64 {
                self.0
            }
        }
        impl TryFrom<u64> for $name {
            type Error = ComfortError;
            fn try_from(raw: u64) -> ComfortResult<Self> {
                Self::new(raw).ok_or_else(|| ComfortError::validation("zero identifier"))
            }
        }
        impl From<$name> for u64 {
            fn from(id: $name) -> u64 {
                id.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}:{}", $prefix, self.0)
            }
        }
    };
}

macro_rules! slug_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);
        impl $name {
            /// Accepts Comfort slugs in canonical lowercase, so two spellings
            /// can never name two different definitions.
            pub fn parse(raw: impl AsRef<str>) -> ComfortResult<Self> {
                let raw = raw.as_ref();
                let slug = SlugId::parse(raw)?;
                if slug.as_str() != raw || raw.bytes().any(|b| b.is_ascii_uppercase()) {
                    return Err(ComfortError::validation(format!(
                        "identifier '{raw}' is not canonical lowercase"
                    )));
                }
                Ok(Self(raw.to_owned()))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl TryFrom<String> for $name {
            type Error = ComfortError;
            fn try_from(raw: String) -> ComfortResult<Self> {
                Self::parse(raw)
            }
        }
        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }
        impl std::borrow::Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

numeric_id! { /** Committed transaction. */ TransactionId, "txn" }
numeric_id! { /** Published domain event. */ EventId, "evnt" }
numeric_id! { /** Item container of any kind. */ ContainerId, "cont" }

slug_id! { /** Dialog definition. */ DialogId }
slug_id! { /** Command definition. */ CommandId }
slug_id! { /** Currency definition. */ CurrencyId }
slug_id! { /** Permission node such as `world.edit`. */ PermissionId }
slug_id! { /** Gameplay definition: recipe, quest, effect, NPC and similar. */ DefId }

/// Block occupying a tile layer. Zero is air. Blocks share the item number space.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct TileId(pub u16);

impl TileId {
    pub const AIR: Self = Self(0);
    pub const fn is_air(self) -> bool {
        self.0 == 0
    }
    pub fn item(self) -> Option<ItemId> {
        ItemId::new(u64::from(self.0))
    }
}

/// Generational entity handle. A handle to a removed entity never resolves to
/// the entity that later reuses its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntityId {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ent:{}v{}", self.index, self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_reject_noncanonical_input_in_every_path() {
        assert!(TransactionId::new(0).is_none());
        assert!(serde_json::from_str::<TransactionId>("0").is_err());
        assert_eq!(DialogId::parse("shop.main").unwrap().as_str(), "shop.main");
        for bad in ["", "Shop", " shop", "a b", "a|b"] {
            assert!(DialogId::parse(bad).is_err(), "{bad:?}");
            assert!(serde_json::from_value::<DialogId>(bad.into()).is_err());
        }
    }
}
