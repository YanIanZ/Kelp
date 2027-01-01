use crate::base::{
    AccountId, CommandId, DefId, DialogId, EntityId, ItemId, PlayerId, TilePos, TransactionId,
    WorldId,
};

macro_rules! events {
    ($($(#[$doc:meta])* $name:ident { $($field:ident: $ty:ty),* $(,)? }),* $(,)?) => {
        /// Fact that has already happened and been committed.
        #[derive(Clone, Debug, PartialEq)]
        pub enum DomainEvent { $($(#[$doc])* $name { $($field: $ty),* }),* }
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum EventKind { $($name),* }
        impl DomainEvent {
            pub fn kind(&self) -> EventKind {
                match self { $(Self::$name { .. } => EventKind::$name),* }
            }
        }
    };
}

events! {
    PlayerConnected { player: PlayerId },
    PlayerDisconnected { player: PlayerId },
    PlayerEnteredWorld { player: PlayerId, world: WorldId },
    PlayerLeftWorld { player: PlayerId, world: WorldId },
    PlayerLevelled { player: PlayerId, level: u32 },
    WorldLoaded { world: WorldId },
    WorldUnloaded { world: WorldId },
    TilesChanged { world: WorldId, revision: u64, tiles: Vec<TilePos> },
    BlockBroken { player: PlayerId, world: WorldId, pos: TilePos, item: ItemId },
    BlockPlaced { player: PlayerId, item: ItemId },
    ItemGained { player: PlayerId, item: ItemId, count: u32 },
    ItemUsed { player: PlayerId, item: ItemId },
    Harvested { player: PlayerId, item: ItemId },
    Planted { player: PlayerId, item: ItemId },
    Bought { player: PlayerId, item: ItemId, count: u32 },
    /// Somebody else paid for it.
    Sold { player: PlayerId, item: ItemId, count: u32 },
    TransactionCommitted { id: TransactionId },
    DialogAnswered { player: PlayerId, dialog: DialogId, action: String },
    CommandExecuted { actor: Option<AccountId>, command: CommandId },
    EntitySpawned { world: WorldId, entity: EntityId },
    EntityRemoved { world: WorldId, entity: EntityId },
    ObjectiveCompleted { player: PlayerId, quest: DefId, objective: DefId },
    QuestCompleted { player: PlayerId, quest: DefId },
    AchievementUnlocked { player: PlayerId, achievement: DefId },
    ModerationApplied { target: AccountId, action: String },
}
