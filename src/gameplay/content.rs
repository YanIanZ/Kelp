use super::*;
use crate::base::{schema::Schema, ComfortError, ComfortResult, DefId};
use crate::items::ItemCatalog;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SCHEMA: Schema = Schema {
    kind: "kelp-content",
    migrations: &[],
    max_bytes: 16 * 1024 * 1024,
};

/// Gameplay definitions loaded together and checked against each other.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContentPack {
    pub loot: Vec<LootTable>,
    pub recipes: Vec<Recipe>,
    pub quests: Vec<Quest>,
    pub dialogues: Vec<DialogueTree>,
    pub npcs: Vec<NpcDefinition>,
    pub events: Vec<GameEvent>,
}

impl ContentPack {
    pub fn from_json(bytes: &[u8]) -> ComfortResult<Self> {
        SCHEMA.decode(bytes)
    }
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        SCHEMA.encode(self)
    }
    pub fn loot_table(&self, id: &DefId) -> ComfortResult<&LootTable> {
        self.loot
            .iter()
            .find(|t| t.id == *id)
            .ok_or_else(|| ComfortError::not_found(format!("loot table {id}")))
    }

    /// Every problem in the pack, or an empty list.
    pub fn check(&self, items: &ItemCatalog) -> Vec<String> {
        let mut problems: Vec<String> = Vec::new();
        let mut note =
            |r: ComfortResult<()>| problems.extend(r.err().map(|e| e.message().to_owned()));
        self.loot.iter().for_each(|x| note(x.validate()));
        self.recipes.iter().for_each(|x| note(x.validate()));
        self.quests.iter().for_each(|x| note(x.validate()));
        self.dialogues.iter().for_each(|x| note(x.validate()));
        self.events.iter().for_each(|x| note(x.validate()));

        fn ids<'a>(
            kind: &str,
            all: impl Iterator<Item = &'a DefId>,
            problems: &mut Vec<String>,
        ) -> BTreeSet<&'a DefId> {
            let mut seen = BTreeSet::new();
            for id in all {
                if !seen.insert(id) {
                    problems.push(format!("duplicate {kind} {id}"));
                }
            }
            seen
        }
        ids("loot table", self.loot.iter().map(|x| &x.id), &mut problems);
        ids("recipe", self.recipes.iter().map(|x| &x.id), &mut problems);
        ids("event", self.events.iter().map(|x| &x.id), &mut problems);
        ids("NPC", self.npcs.iter().map(|x| &x.id), &mut problems);
        let quests = ids("quest", self.quests.iter().map(|x| &x.id), &mut problems);
        let dialogues = ids(
            "dialogue",
            self.dialogues.iter().map(|x| &x.id),
            &mut problems,
        );

        let mut item = |owner: &DefId, id| {
            if items.get(id).is_none() {
                problems.push(format!("{owner} refers to unknown {id}"));
            }
        };
        self.loot
            .iter()
            .for_each(|t| t.items().for_each(|i| item(&t.id, i)));
        for r in &self.recipes {
            r.cost
                .items
                .keys()
                .chain(r.output.items.keys())
                .for_each(|i| item(&r.id, *i));
        }
        for q in &self.quests {
            q.reward.items.keys().for_each(|i| item(&q.id, *i));
            for o in &q.objectives {
                match o.goal {
                    Goal::Gain(i) | Goal::Use(i) | Goal::Break(i) | Goal::Harvest(i) => {
                        item(&q.id, i)
                    }
                    Goal::Visit(_)
                    | Goal::Level
                    | Goal::AnyBroken
                    | Goal::AnyPlaced
                    | Goal::AnyPlanted
                    | Goal::AnyHarvested
                    | Goal::AnyBought
                    | Goal::AnySold => {}
                }
            }
        }
        let quest_links = self
            .quests
            .iter()
            .flat_map(|q| q.requires.iter().map(move |r| (&q.id, r)))
            .chain(
                self.npcs
                    .iter()
                    .flat_map(|n| n.quests.iter().map(move |r| (&n.id, r))),
            )
            .chain(
                self.events
                    .iter()
                    .flat_map(|e| e.quests.iter().map(move |r| (&e.id, r))),
            );
        for (owner, id) in quest_links {
            if !quests.contains(id) {
                problems.push(format!("{owner} refers to unknown quest {id}"));
            }
        }
        for n in &self.npcs {
            if n.dialogue.as_ref().is_some_and(|d| !dialogues.contains(d)) {
                problems.push(format!("{} refers to an unknown dialogue", n.id));
            }
        }
        // Quests that wait for each other can never be started.
        let mut unlocked: BTreeSet<&DefId> = BTreeSet::new();
        let requires: BTreeMap<_, _> = self.quests.iter().map(|q| (&q.id, &q.requires)).collect();
        while let Some(id) = requires
            .iter()
            .find(|(id, r)| !unlocked.contains(*id) && r.iter().all(|x| unlocked.contains(x)))
            .map(|(id, _)| *id)
        {
            unlocked.insert(id);
        }
        problems.extend(
            quests
                .difference(&unlocked)
                .map(|id| format!("quest {id} can never be unlocked")),
        );
        problems
    }
}
