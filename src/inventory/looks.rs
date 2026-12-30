use crate::base::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Item numbers by place on the body. Zero is bare.
pub type Outfit = [u16; 9];

/// What every account wears. The clothes themselves stay in the bags.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looks {
    worn: BTreeMap<AccountId, Outfit>,
}

impl Looks {
    pub fn of(&self, account: AccountId) -> Outfit {
        self.worn.get(&account).copied().unwrap_or_default()
    }
    /// Nothing is kept for an account that wears nothing.
    pub fn set(&mut self, account: AccountId, outfit: Outfit) {
        match outfit == Outfit::default() {
            true => self.worn.remove(&account),
            false => self.worn.insert(account, outfit),
        };
    }
}
