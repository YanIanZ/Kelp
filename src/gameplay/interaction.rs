use crate::base::{AccountId, ComfortError, ComfortResult, DefId, PermissionId, TilePos, Vec2};
use crate::items::ItemDefinition;
use crate::permissions::Access;
use crate::worlds::{navigation, World};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trigger {
    /// Punching or tapping the block.
    Activate,
    /// Using an item on the block.
    UseItem,
    /// Walking onto the tile.
    Touch,
}

/// Declared requirements of an interaction. The registry enforces them, so that
/// handlers cannot forget one.
#[derive(Clone, Debug, PartialEq)]
pub struct Interaction {
    pub id: DefId,
    /// Slug of the block.
    pub block: DefId,
    pub trigger: Trigger,
    pub range: f32,
    pub access: Access,
    pub permission: Option<PermissionId>,
    /// Tag the held item must have.
    pub tool: Option<String>,
    pub cooldown_ms: u64,
}

#[derive(Clone, Debug)]
pub struct InteractionBuilder(ComfortResult<Interaction>);

impl InteractionBuilder {
    pub fn new(id: &str, block: &str, trigger: Trigger) -> Self {
        Self(DefId::parse(id).and_then(|id| {
            Ok(Interaction {
                id,
                block: DefId::parse(block)?,
                trigger,
                range: 5.0,
                access: Access::Interact,
                permission: None,
                tool: None,
                cooldown_ms: 200,
            })
        }))
    }
    fn with(self, edit: impl FnOnce(&mut Interaction)) -> Self {
        Self(self.0.map(|mut i| {
            edit(&mut i);
            i
        }))
    }
    pub fn range(self, tiles: f32) -> Self {
        self.with(|i| i.range = tiles)
    }
    pub fn access(self, access: Access) -> Self {
        self.with(|i| i.access = access)
    }
    pub fn requires(self, permission: PermissionId) -> Self {
        self.with(|i| i.permission = Some(permission))
    }
    pub fn tool(self, tag: &str) -> Self {
        self.with(|i| i.tool = Some(tag.into()))
    }
    pub fn cooldown(self, ms: u64) -> Self {
        self.with(|i| i.cooldown_ms = ms)
    }
    pub fn build(self) -> ComfortResult<Interaction> {
        self.0.and_then(|i| {
            if (0.5..=32.0).contains(&i.range) {
                Ok(i)
            } else {
                Err(ComfortError::validation("range must be 0.5 to 32 tiles"))
            }
        })
    }
}

/// Server-side facts about an attempt. Only `at` comes from the client.
pub struct Attempt<'a> {
    pub account: AccountId,
    /// Center of the player's body.
    pub from: Vec2,
    pub at: TilePos,
    pub trigger: Trigger,
    pub held: Option<&'a ItemDefinition>,
    pub authorize: &'a dyn Fn(&PermissionId) -> bool,
}

#[derive(Clone, Debug, Default)]
pub struct Interactions(BTreeMap<(DefId, Trigger), Interaction>);

impl Interactions {
    pub fn register(&mut self, i: Interaction) -> ComfortResult<()> {
        let key = (i.block.clone(), i.trigger);
        if self.0.contains_key(&key) {
            return Err(ComfortError::conflict(format!(
                "duplicate interaction for {}",
                i.block
            )));
        }
        self.0.insert(key, i);
        Ok(())
    }
    /// Finds the interaction and checks everything except its cooldown, which
    /// belongs to the player.
    pub fn resolve(
        &self,
        world: &World,
        catalog: &crate::items::ItemCatalog,
        a: &Attempt,
    ) -> ComfortResult<&Interaction> {
        let tile = world
            .tile(a.at)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        let i = catalog
            .block(tile.fg)
            .and_then(|b| self.0.get(&(b.slug.clone(), a.trigger)))
            .ok_or_else(|| ComfortError::not_found("nothing to interact with"))?;
        if !navigation::can_reach(world.grid(), a.from, a.at, i.range) {
            return Err(ComfortError::forbidden("out of reach"));
        }
        if world.access_at(a.account, a.at) < i.access
            || i.permission.as_ref().is_some_and(|p| !(a.authorize)(p))
        {
            return Err(ComfortError::forbidden("not allowed here"));
        }
        if i.tool
            .as_ref()
            .is_some_and(|t| !a.held.is_some_and(|h| h.has_tag(t)))
        {
            return Err(ComfortError::conflict("needs a different tool"));
        }
        Ok(i)
    }

    /// Everything around a player they could use now, nearest first, to show
    /// hints. `attempt.at` is ignored.
    pub fn available<'a>(
        &'a self,
        world: &World,
        catalog: &crate::items::ItemCatalog,
        attempt: &Attempt,
    ) -> Vec<(TilePos, &'a Interaction)> {
        let reach = self.0.values().map(|i| i.range).fold(0.0, f32::max);
        if !attempt.from.is_finite() {
            return Vec::new();
        }
        let area = crate::base::TileRect::new(attempt.from.tile(), 1, 1)
            .inflate(reach.ceil() as u32)
            .intersection(&world.dimensions().rect());
        let mut found: Vec<_> = area
            .iter()
            .filter_map(|at| {
                let i = self.resolve(world, catalog, &Attempt { at, ..*attempt });
                Some((at, i.ok()?))
            })
            .collect();
        let distance = |p: &TilePos| p.center().distance(attempt.from);
        found.sort_by(|(a, _), (b, _)| distance(a).total_cmp(&distance(b)).then(a.cmp(b)));
        found
    }
}
