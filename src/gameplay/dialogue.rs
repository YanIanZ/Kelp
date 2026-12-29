use crate::base::{ComfortError, ComfortResult, DefId, ItemId};
use crate::dialogs::{Dialog, DialogBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueChoice {
    pub text: String,
    /// `None` ends the conversation.
    #[serde(default)]
    pub next: Option<String>,
    /// Hidden unless this quest was claimed.
    #[serde(default)]
    pub requires_quest: Option<DefId>,
    /// Name of game logic to run, such as `start:first-dig`.
    #[serde(default)]
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueNode {
    pub text: String,
    pub choices: Vec<DialogueChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueTree {
    pub id: DefId,
    pub start: String,
    pub nodes: BTreeMap<String, DialogueNode>,
}

impl DialogueTree {
    /// Every link must lead somewhere and every node must be reachable.
    pub fn validate(&self) -> ComfortResult<()> {
        let fail = |why: String| {
            Err(ComfortError::validation(format!(
                "dialogue {}: {why}",
                self.id
            )))
        };
        let mut seen = BTreeSet::new();
        let mut open = vec![&self.start];
        while let Some(name) = open.pop() {
            let Some(node) = self.nodes.get(name) else {
                return fail(format!("missing node '{name}'"));
            };
            if node.text.trim().is_empty() || node.choices.len() > 8 {
                return fail(format!("node '{name}' needs text and at most 8 choices"));
            }
            if seen.insert(name) {
                open.extend(node.choices.iter().filter_map(|c| c.next.as_ref()));
            }
        }
        match self.nodes.keys().find(|n| !seen.contains(n)) {
            Some(name) => fail(format!("node '{name}' is unreachable")),
            None => Ok(()),
        }
    }
    fn visible(
        &self,
        node: &str,
        done: &BTreeSet<DefId>,
    ) -> ComfortResult<Vec<(usize, &DialogueChoice)>> {
        let node = self
            .nodes
            .get(node)
            .ok_or_else(|| ComfortError::not_found("dialogue node"))?;
        let shown = |c: &DialogueChoice| c.requires_quest.as_ref().is_none_or(|q| done.contains(q));
        Ok(node
            .choices
            .iter()
            .enumerate()
            .filter(|(_, c)| shown(c))
            .collect())
    }
    /// Choice for a dialog action, re-checking its condition.
    pub fn choose(
        &self,
        node: &str,
        action: &str,
        done: &BTreeSet<DefId>,
    ) -> ComfortResult<&DialogueChoice> {
        let index: Option<usize> = action.strip_prefix("choice.").and_then(|n| n.parse().ok());
        self.visible(node, done)?
            .into_iter()
            .find(|(i, _)| Some(*i) == index)
            .map(|(_, c)| c)
            .ok_or_else(|| ComfortError::forbidden("this answer is not available"))
    }
}

/// Builds a [`DialogueTree`].
#[derive(Clone, Debug)]
pub struct DialogueTreeBuilder {
    id: String,
    start: Option<String>,
    nodes: BTreeMap<String, DialogueNode>,
    current: String,
}

impl DialogueTreeBuilder {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            start: None,
            nodes: BTreeMap::new(),
            current: String::new(),
        }
    }
    /// Begins a node. The first one starts the conversation.
    pub fn say(mut self, node: &str, text: &str) -> Self {
        self.start.get_or_insert_with(|| node.into());
        self.nodes.insert(
            node.into(),
            DialogueNode {
                text: text.into(),
                choices: Vec::new(),
            },
        );
        self.current = node.into();
        self
    }
    fn choice(mut self, choice: DialogueChoice) -> Self {
        if let Some(node) = self.nodes.get_mut(&self.current) {
            node.choices.push(choice);
        }
        self
    }
    /// Answer leading to another node.
    pub fn answer(self, text: &str, next: &str) -> Self {
        self.choice(DialogueChoice {
            text: text.into(),
            next: Some(next.into()),
            requires_quest: None,
            action: None,
        })
    }
    /// Answer that runs game logic and ends the conversation.
    pub fn act(self, text: &str, action: &str) -> Self {
        self.choice(DialogueChoice {
            text: text.into(),
            next: None,
            requires_quest: None,
            action: Some(action.into()),
        })
    }
    /// Shows the last answer only after a quest was claimed.
    pub fn after_quest(mut self, quest: DefId) -> Self {
        if let Some(c) = self
            .nodes
            .get_mut(&self.current)
            .and_then(|n| n.choices.last_mut())
        {
            c.requires_quest = Some(quest);
        }
        self
    }
    pub fn build(self) -> ComfortResult<DialogueTree> {
        let tree = DialogueTree {
            id: DefId::parse(self.id)?,
            start: self.start.unwrap_or_default(),
            nodes: self.nodes,
        };
        tree.validate()?;
        Ok(tree)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NpcDefinition {
    pub id: DefId,
    pub name: String,
    pub dialogue: Option<DefId>,
    /// Item shown as the portrait.
    #[serde(default)]
    pub icon: Option<ItemId>,
    #[serde(default)]
    pub quests: BTreeSet<DefId>,
    /// Distance in tiles within which players may talk to the NPC.
    pub range: u8,
}

impl NpcDefinition {
    /// Dialog for one node. Answers arrive as actions `choice.N`.
    pub fn dialog(
        &self,
        tree: &DialogueTree,
        node: &str,
        done: &BTreeSet<DefId>,
    ) -> ComfortResult<Dialog> {
        let choices = tree.visible(node, done)?;
        let builder: DialogBuilder =
            Dialog::new(&format!("npc.{}", self.id)).title(self.name.as_str());
        match self.icon {
            Some(icon) => builder.icon(icon),
            None => builder,
        }
        .text(tree.nodes[node].text.as_str())
        .each(choices, |d, (i, c)| {
            d.action_button(&format!("choice.{i}"), &c.text)
        })
        .close_button("Goodbye")
        .build()
    }
}

#[derive(Clone, Debug)]
pub struct NpcBuilder {
    id: String,
    npc: (String, Option<DefId>, Option<ItemId>, BTreeSet<DefId>, u8),
}

impl NpcBuilder {
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            npc: (name.into(), None, None, BTreeSet::new(), 4),
        }
    }
    pub fn dialogue(mut self, tree: DefId) -> Self {
        self.npc.1 = Some(tree);
        self
    }
    pub fn icon(mut self, item: ItemId) -> Self {
        self.npc.2 = Some(item);
        self
    }
    pub fn quest(mut self, quest: DefId) -> Self {
        self.npc.3.insert(quest);
        self
    }
    pub fn range(mut self, tiles: u8) -> Self {
        self.npc.4 = tiles;
        self
    }
    pub fn build(self) -> ComfortResult<NpcDefinition> {
        let (name, dialogue, icon, quests, range) = self.npc;
        if name.trim().is_empty() || !(1..=16).contains(&range) {
            return Err(ComfortError::validation(format!(
                "NPC {} is invalid",
                self.id
            )));
        }
        Ok(NpcDefinition {
            id: DefId::parse(self.id)?,
            name,
            dialogue,
            icon,
            quests,
            range,
        })
    }
}
