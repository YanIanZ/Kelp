use crate::base::{
    AccountId, ComfortError, ComfortResult, Cooldowns, DefId, ItemId, PermissionId, PlayerId,
    TilePos,
};
use crate::inventory::Container;
use crate::items::{ItemCatalog, ItemCategory, ItemDefinition};

/// Items a behaviour applies to. The most specific registration wins.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemMatch {
    Slug(DefId),
    Tag(String),
    Category(ItemCategory),
}

impl ItemMatch {
    fn matches(&self, item: &ItemDefinition) -> bool {
        match self {
            Self::Slug(slug) => item.slug == *slug,
            Self::Tag(tag) => item.has_tag(tag),
            Self::Category(category) => item.category == *category,
        }
    }
}

/// Someone using an item from a container they own. `item` and `target` come
/// from the client.
pub struct ItemUse<'a> {
    pub player: PlayerId,
    pub account: AccountId,
    pub bag: &'a Container,
    pub item: ItemId,
    pub target: Option<TilePos>,
    pub now: u64,
    pub authorize: &'a dyn Fn(&PermissionId) -> bool,
}

type Handler<C, T> =
    Box<dyn Fn(&mut C, &ItemDefinition, &ItemUse) -> ComfortResult<T> + Send + Sync>;

struct Behavior<C, T> {
    applies: ItemMatch,
    cooldown_ms: u64,
    needs_target: bool,
    handler: Handler<C, T>,
}

/// What happens when an item is used, by slug, tag or category. `T` is the
/// result, for example a transaction to commit. Nothing is taken from the bag
/// here, so a handler that consumes the item says so in its transaction.
pub struct ItemBehaviors<C, T> {
    all: Vec<Behavior<C, T>>,
    cooldowns: Cooldowns<(PlayerId, ItemMatch)>,
}

impl<C, T> Default for ItemBehaviors<C, T> {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            cooldowns: Cooldowns::new(100_000),
        }
    }
}

impl<C, T> ItemBehaviors<C, T> {
    pub fn on(
        &mut self,
        applies: ItemMatch,
        cooldown_ms: u64,
        handler: impl Fn(&mut C, &ItemDefinition, &ItemUse) -> ComfortResult<T> + Send + Sync + 'static,
    ) -> ComfortResult<()> {
        self.add(applies, cooldown_ms, false, Box::new(handler))
    }
    /// Like [`Self::on`], for items that are used on a tile.
    pub fn on_tile(
        &mut self,
        applies: ItemMatch,
        cooldown_ms: u64,
        handler: impl Fn(&mut C, &ItemDefinition, &ItemUse) -> ComfortResult<T> + Send + Sync + 'static,
    ) -> ComfortResult<()> {
        self.add(applies, cooldown_ms, true, Box::new(handler))
    }
    fn add(
        &mut self,
        applies: ItemMatch,
        cooldown_ms: u64,
        needs_target: bool,
        handler: Handler<C, T>,
    ) -> ComfortResult<()> {
        if self.all.iter().any(|b| b.applies == applies) {
            return Err(ComfortError::conflict(format!(
                "duplicate behaviour for {applies:?}"
            )));
        }
        self.all.push(Behavior {
            applies,
            cooldown_ms,
            needs_target,
            handler,
        });
        // Slugs before tags before categories.
        self.all.sort_by(|a, b| a.applies.cmp(&b.applies));
        Ok(())
    }

    /// Checks possession, permission and cooldown, then runs the handler. A
    /// handler that fails does not start the cooldown.
    pub fn use_item(
        &mut self,
        context: &mut C,
        catalog: &ItemCatalog,
        u: &ItemUse,
    ) -> ComfortResult<T> {
        if u.bag.owner() != Some(u.account) || u.bag.available(u.item) == 0 {
            return Err(ComfortError::conflict("you do not have that item"));
        }
        let item = catalog.require(u.item)?;
        if item.permission.as_ref().is_some_and(|p| !(u.authorize)(p)) {
            return Err(ComfortError::forbidden("you may not use that item"));
        }
        let b = self
            .all
            .iter()
            .find(|b| b.applies.matches(item))
            .ok_or_else(|| ComfortError::not_found("this item has no use"))?;
        if b.needs_target && u.target.is_none() {
            return Err(ComfortError::validation("choose a tile"));
        }
        let key = (u.player, b.applies.clone());
        if self.cooldowns.remaining(&key, u.now) > 0 {
            return Err(ComfortError::rate_limited("wait before using that again"));
        }
        let out = (b.handler)(context, item, u)?;
        if b.cooldown_ms > 0 {
            self.cooldowns.start(key, u.now, b.cooldown_ms)?;
        }
        Ok(out)
    }

    /// Items without any behaviour, for content checks.
    pub fn unused<'a>(
        &'a self,
        catalog: &'a ItemCatalog,
    ) -> impl Iterator<Item = &'a ItemDefinition> {
        catalog
            .iter()
            .filter(|i| !self.all.iter().any(|b| b.applies.matches(i)))
    }
}
