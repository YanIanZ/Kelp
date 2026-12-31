use crate::base::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Item numbers by place on the body. Zero is bare.
pub type Outfit = [u16; 9];

/// Colors that a player has chosen. None is as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hair: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eyes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pupils: Option<u32>,
}

/// What every account wears. The clothes themselves stay in the bags.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looks {
    worn: BTreeMap<AccountId, Outfit>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    colors: BTreeMap<AccountId, Colors>,
}

impl Looks {
    pub fn of(&self, account: AccountId) -> Outfit {
        self.worn.get(&account).copied().unwrap_or_default()
    }
    pub fn colors(&self, account: AccountId) -> Colors {
        self.colors.get(&account).copied().unwrap_or_default()
    }
    pub fn color(&mut self, account: AccountId, colors: Colors) {
        match colors == Colors::default() {
            true => self.colors.remove(&account),
            false => self.colors.insert(account, colors),
        };
    }
    /// Nothing is kept for an account that wears nothing.
    pub fn set(&mut self, account: AccountId, outfit: Outfit) {
        match outfit == Outfit::default() {
            true => self.worn.remove(&account),
            false => self.worn.insert(account, outfit),
        };
    }
}
