use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, DefId};
use crate::economy::{Bundle, TransactionBuilder};
use serde::{Deserialize, Serialize};

/// Crafting, cooking, smelting: consumes one bundle and produces another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: DefId,
    pub cost: Bundle,
    pub output: Bundle,
    /// Tag of the block that must be nearby.
    #[serde(default)]
    pub station: Option<String>,
    #[serde(default)]
    pub min_level: u32,
    #[serde(default)]
    pub experience: u64,
}

impl Recipe {
    pub fn validate(&self) -> ComfortResult<()> {
        let zero =
            |b: &Bundle| b.items.values().any(|n| *n == 0) || b.money.values().any(|n| *n == 0);
        // An output that contains its own input would create value on its own.
        let circular = self
            .output
            .items
            .iter()
            .any(|(i, n)| self.cost.items.get(i).is_some_and(|c| c <= n));
        if self.cost.is_empty()
            || self.output.is_empty()
            || zero(&self.cost)
            || zero(&self.output)
            || circular
        {
            return Err(ComfortError::validation(format!(
                "recipe {} is invalid",
                self.id
            )));
        }
        Ok(())
    }
    /// Checks requirements and builds the transaction for `times` repetitions.
    /// The key identifies this request, so a retry cannot craft twice.
    #[allow(clippy::too_many_arguments)]
    pub fn craft(
        &self,
        key: &str,
        account: AccountId,
        bag: ContainerId,
        times: u32,
        level: u32,
        stations: &[String],
    ) -> ComfortResult<TransactionBuilder> {
        if !(1..=100).contains(&times) {
            return Err(ComfortError::validation(
                "craft between 1 and 100 at a time",
            ));
        }
        if level < self.min_level {
            return Err(ComfortError::forbidden(format!(
                "requires level {}",
                self.min_level
            )));
        }
        if self.station.as_ref().is_some_and(|s| !stations.contains(s)) {
            return Err(ComfortError::forbidden(
                "the required station is not nearby",
            ));
        }
        Ok(TransactionBuilder::new(key, &format!("craft {}", self.id))?
            .charge(account, bag, &self.cost.times(times)?)
            .reward(account, bag, &self.output.times(times)?))
    }
}

#[derive(Clone, Debug)]
pub struct RecipeBuilder {
    id: String,
    cost: Bundle,
    output: Bundle,
    station: Option<String>,
    min_level: u32,
    experience: u64,
}

impl RecipeBuilder {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            cost: Bundle::default(),
            output: Bundle::default(),
            station: None,
            min_level: 0,
            experience: 0,
        }
    }
    pub fn cost(mut self, cost: Bundle) -> Self {
        self.cost = cost;
        self
    }
    pub fn output(mut self, output: Bundle) -> Self {
        self.output = output;
        self
    }
    pub fn station(mut self, tag: &str) -> Self {
        self.station = Some(tag.into());
        self
    }
    pub fn level(mut self, min: u32) -> Self {
        self.min_level = min;
        self
    }
    pub fn experience(mut self, amount: u64) -> Self {
        self.experience = amount;
        self
    }
    pub fn build(self) -> ComfortResult<Recipe> {
        let recipe = Recipe {
            id: DefId::parse(self.id)?,
            cost: self.cost,
            output: self.output,
            station: self.station,
            min_level: self.min_level,
            experience: self.experience,
        };
        recipe.validate()?;
        Ok(recipe)
    }
}
