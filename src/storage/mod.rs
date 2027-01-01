//! Durable state on top of Comfort's [`KeyValueStore`].
//!
//! Commit order is always: validate, store, publish. If the process dies after
//! storing, recovery yields the committed state. If it dies before, nobody saw
//! the change.
mod accounts;
pub use accounts::{Account, Point};

use crate::base::{schema::Schema, AccountId, ComfortError, ComfortResult, WorldId};
use crate::economy::{CurrencyRegistry, Economy, JournalEntry, Prepared, Receipt, ReceiptPins};
use crate::events::Calendar;
use crate::gameplay::{Auction, AuctionStep, Offer};
use crate::gameplay::{Collections, Progress, QuestLogs};
use crate::inventory::{Kennels, Looks};
use crate::items::ItemCatalog;
use crate::permissions::Permissions;
use crate::players::PlayerSnapshot;
use crate::social::{Groups, GuildLeague, Moderation, Relations};
use crate::worlds::{World, WorldEdit};
use comfort::prelude::{KeyValueStore, StorageActor, VersionToken};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Below Comfort's limit of 4 MiB per value.
const PART: usize = 3 * 1024 * 1024;
const MAX_PARTS: u32 = 64;
/// Comfort's stores return at most this many keys without saying so.
const MAX_KEYS: usize = 10_000;

const HEAD: Schema = Schema {
    kind: "kelp-blob",
    migrations: &[],
    max_bytes: 1024,
};
const JOURNAL: Schema = Schema {
    kind: "kelp-journal",
    migrations: &[],
    max_bytes: PART,
};
const ECONOMY: Schema = Schema {
    kind: "kelp-economy",
    migrations: &[],
    max_bytes: PART * MAX_PARTS as usize,
};

const PERMISSIONS: Schema = Schema {
    kind: "kelp-permissions",
    migrations: &[],
    max_bytes: PART * 4,
};

const AUCTION: Schema = Schema {
    kind: "kelp-auction",
    migrations: &[],
    max_bytes: 64 * 1024,
};

const OFFERS: Schema = Schema {
    kind: "kelp-offers",
    migrations: &[],
    max_bytes: PART,
};
const RELATIONS: Schema = Schema {
    kind: "kelp-relations",
    migrations: &[],
    max_bytes: PART * 4,
};
const GROUPS: Schema = Schema {
    kind: "kelp-groups",
    migrations: &[],
    max_bytes: PART * 4,
};
const GUILD_LEAGUE: Schema = Schema {
    kind: "kelp-guild-league",
    migrations: &[],
    max_bytes: PART * 4,
};
const CALENDAR: Schema = Schema {
    kind: "kelp-calendar",
    migrations: &[],
    max_bytes: PART * 4,
};
const PROGRESS: Schema = Schema {
    kind: "kelp-progress",
    migrations: &[],
    max_bytes: PART * 4,
};
const QUESTS: Schema = Schema {
    kind: "kelp-quests",
    migrations: &[],
    max_bytes: PART * 4,
};
const COLLECTIONS: Schema = Schema {
    kind: "kelp-collections",
    migrations: &[],
    max_bytes: PART * 4,
};
const LOOKS: Schema = Schema {
    kind: "kelp-looks",
    migrations: &[],
    max_bytes: PART * 4,
};
const KENNELS: Schema = Schema {
    kind: "kelp-kennels",
    migrations: &[],
    max_bytes: PART * 4,
};
const MODERATION: Schema = Schema {
    kind: "kelp-moderation",
    migrations: &[],
    max_bytes: PART * 4,
};
const ARCHIVE: Schema = Schema {
    kind: "kelp-receipts",
    migrations: &[],
    max_bytes: PART * MAX_PARTS as usize,
};

/// Points to the parts of the current version of a value.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Head {
    generation: u64,
    parts: u32,
    bytes: u64,
    checksum: String,
    /// Meaning depends on the namespace, for example a world revision.
    revision: u64,
}

/// Optimistic lock for a stored value. Pass it back when saving, so that two
/// writers cannot silently overwrite each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version(VersionToken);

impl Version {
    /// The value must not exist yet.
    pub const NEW: Self = Self(VersionToken::INITIAL);
}

/// State after a restart.
#[derive(Debug)]
pub struct Recovered {
    pub economy: Economy,
    /// Tile edits still in the journal, oldest first. Worlds must be passed
    /// through [`Self::replay`] before use, because their snapshot may be older.
    pub edits: BTreeMap<WorldId, Vec<WorldEdit>>,
    /// Newest journal entry, to find out whether an interrupted commit was stored.
    pub last: Option<JournalEntry>,
}

impl Recovered {
    /// Applies journaled edits and returns whether the world must be saved.
    pub fn replay(&self, world: &mut World) -> ComfortResult<bool> {
        let mut changed = false;
        for edit in self.edits.get(world.id()).into_iter().flatten() {
            changed |= world.apply_edit(edit)?;
        }
        Ok(changed)
    }
}

/// An auction together with the version it was stored under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredAuction {
    auction: Auction,
    version: Version,
}
impl std::ops::Deref for StoredAuction {
    type Target = Auction;
    fn deref(&self) -> &Auction {
        &self.auction
    }
}

pub struct Repository<'a> {
    store: &'a dyn KeyValueStore,
}

impl<'a> Repository<'a> {
    pub fn new(store: &'a dyn KeyValueStore) -> Self {
        Self { store }
    }

    /// Writes parts under a new generation, then switches the head in one step.
    async fn put(
        &self,
        ns: &str,
        key: &str,
        bytes: &[u8],
        revision: u64,
        expected: Version,
    ) -> ComfortResult<Version> {
        let old = self.head(ns, key).await?;
        if old.as_ref().map_or(Version::NEW, |(_, v)| *v) != expected {
            return Err(ComfortError::conflict(format!(
                "{ns}/{key} was changed by someone else"
            )));
        }
        let generation = old.as_ref().map_or(1, |(h, _)| h.generation + 1);
        let parts: Vec<&[u8]> = bytes.chunks(PART).collect();
        let head = Head {
            generation,
            parts: crate::base::num::convert(parts.len())?,
            bytes: bytes.len() as u64,
            checksum: format!("{:016x}", crate::base::num::fnv1a(bytes)),
            revision,
        };
        if head.parts == 0 || head.parts > MAX_PARTS {
            return Err(ComfortError::limit_exceeded(
                "value has an unsupported size",
            ));
        }
        for (i, part) in parts.into_iter().enumerate() {
            let name = part_name(key, generation, i as u32);
            // Overwrites leftovers of an interrupted save of the same generation.
            self.store
                .put_cas(StorageActor::System, ns, &name, part.to_vec().into(), None)
                .await?;
        }
        let head = HEAD.encode(&head)?.into();
        let version = self
            .store
            .put_cas(StorageActor::System, ns, key, head, Some(expected.0))
            .await?;
        if let Some((old, _)) = old {
            for i in 0..old.parts {
                // The old parts are unreachable, so failing to delete them is harmless.
                let _ = self
                    .store
                    .delete(StorageActor::System, ns, &part_name(key, old.generation, i))
                    .await;
            }
        }
        Ok(Version(version))
    }
    async fn head(&self, ns: &str, key: &str) -> ComfortResult<Option<(Head, Version)>> {
        let Some((bytes, version)) = self.store.get(ns, key).await? else {
            return Ok(None);
        };
        Ok(Some((HEAD.decode(&bytes)?, Version(version))))
    }
    async fn get(&self, ns: &str, key: &str) -> ComfortResult<Option<(Vec<u8>, Head, Version)>> {
        let Some((head, version)) = self.head(ns, key).await? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        for i in 0..head.parts.min(MAX_PARTS) {
            let part = self
                .store
                .get(ns, &part_name(key, head.generation, i))
                .await?;
            bytes.extend_from_slice(
                &part
                    .ok_or_else(|| ComfortError::storage(format!("{ns}/{key} is incomplete")))?
                    .0,
            );
        }
        if bytes.len() as u64 != head.bytes
            || head.checksum != format!("{:016x}", crate::base::num::fnv1a(&bytes))
        {
            return Err(ComfortError::storage(format!("{ns}/{key} is damaged")));
        }
        Ok(Some((bytes, head, version)))
    }

    pub async fn save_player(
        &self,
        player: &PlayerSnapshot,
        expected: Version,
    ) -> ComfortResult<Version> {
        player.validate()?;
        let key = player.account.get().to_string();
        self.put("player", &key, &player.to_json()?, 0, expected)
            .await
    }
    pub async fn load_player(
        &self,
        account: AccountId,
    ) -> ComfortResult<Option<(PlayerSnapshot, Version)>> {
        let Some((bytes, _, version)) = self.get("player", &account.get().to_string()).await?
        else {
            return Ok(None);
        };
        let player = PlayerSnapshot::from_json(&bytes)?;
        if player.account != account {
            return Err(ComfortError::storage(
                "player record belongs to another account",
            ));
        }
        Ok(Some((player, version)))
    }

    /// Stores a complete snapshot, after which older deltas no longer apply.
    pub async fn save_world(&self, world: &World, expected: Version) -> ComfortResult<Version> {
        self.put(
            "world",
            world.id().as_str(),
            &world.to_snapshot()?,
            world.revision(),
            expected,
        )
        .await
    }
    /// Stores only the chunks changed since the last complete snapshot. Do not
    /// call [`World::mark_saved`] afterwards.
    pub async fn save_world_delta(&self, world: &World) -> ComfortResult<()> {
        let id = world.id().as_str();
        let (base, _) = self
            .head("world", id)
            .await?
            .ok_or_else(|| ComfortError::not_found("base snapshot"))?;
        let previous = self.head("world-delta", id).await?;
        let expected = previous.map_or(Version::NEW, |(_, v)| v);
        self.put(
            "world-delta",
            id,
            &world.to_delta(base.revision)?,
            base.revision,
            expected,
        )
        .await
        .map(drop)
    }
    pub async fn load_world(&self, id: &WorldId) -> ComfortResult<Option<(World, Version)>> {
        let Some((bytes, head, version)) = self.get("world", id.as_str()).await? else {
            return Ok(None);
        };
        let base = World::from_snapshot(&bytes)?;
        if base.id() != id {
            return Err(ComfortError::storage("snapshot belongs to another world"));
        }
        // A delta for an older snapshot was superseded by the current one.
        let world = match self.get("world-delta", id.as_str()).await? {
            Some((delta, d, _)) if d.revision == head.revision => base.with_delta(&delta)?,
            _ => base,
        };
        Ok(Some((world, version)))
    }

    /// Stores the journal entry and then publishes the change in memory. This is
    /// the only way value should change while the server runs. If storing fails
    /// for an unknown reason, reload with [`Self::load_economy`].
    pub async fn commit(
        &self,
        economy: &mut Economy,
        prepared: Prepared,
    ) -> ComfortResult<Option<Receipt>> {
        if !prepared.is_replay() {
            let entry = prepared.journal();
            if entry.sequence != economy.revision() + 1 {
                return Err(ComfortError::conflict("economy changed, prepare again"));
            }
            self.append(&entry).await?;
        }
        economy.commit(prepared)
    }
    /// Stores an entry built with [`Economy::absorb`]. If this fails, the changes
    /// in memory must be replaced with what is stored.
    pub async fn append(&self, entry: &JournalEntry) -> ComfortResult<()> {
        let bytes = JOURNAL.encode(entry)?.into();
        let key = journal_key(entry.sequence);
        let new = Some(VersionToken::INITIAL);
        self.store
            .put_cas(StorageActor::System, "journal", &key, bytes, new)
            .await
            .map(drop)
    }
    /// Folds the journal into a snapshot. Safe to interrupt at any point.
    pub async fn checkpoint(&self, economy: &Economy) -> ComfortResult<()> {
        self.snapshot_economy(economy).await?;
        while self.trim_journal(256).await? > 0 {}
        Ok(())
    }
    /// Stores a snapshot and keeps the journal for [`Self::trim_journal`].
    pub async fn snapshot_economy(&self, economy: &Economy) -> ComfortResult<()> {
        let old = self.head("economy", "state").await?;
        let expected = old.map_or(Version::NEW, |(_, v)| v);
        self.put(
            "economy",
            "state",
            &ECONOMY.encode(economy)?,
            economy.revision(),
            expected,
        )
        .await
        .map(drop)
    }
    /// Deletes up to `limit` entries that the snapshot contains, oldest first,
    /// and returns how many. Fails before deleting an entry whose tile edits are
    /// not yet in a stored world, because it is then the only record of them.
    pub async fn trim_journal(&self, limit: usize) -> ComfortResult<usize> {
        self.trim_journal_to(limit, u64::MAX).await
    }
    /// [`Self::trim_journal`] for entries up to a sequence number.
    pub async fn trim_journal_to(&self, limit: usize, last: u64) -> ComfortResult<usize> {
        let folded = self
            .head("economy", "state")
            .await?
            .map_or(0, |(h, _)| h.revision)
            .min(last);
        let mut stored: BTreeMap<WorldId, u64> = BTreeMap::new();
        let mut deleted = 0;
        for key in self.store.list_keys("journal", "", limit).await? {
            if key.parse::<u64>().map_or(true, |n| n > folded) {
                break;
            }
            let Some((bytes, _)) = self.store.get("journal", &key).await? else {
                continue;
            };
            for edit in JOURNAL.decode::<JournalEntry>(&bytes)?.worlds {
                let saved = match stored.get(&edit.world) {
                    Some(revision) => *revision,
                    None => {
                        let world = self.load_world(&edit.world).await?;
                        let revision = world.map_or(0, |(w, _)| w.revision());
                        stored.insert(edit.world.clone(), revision);
                        revision
                    }
                };
                if saved < edit.revision {
                    return Err(ComfortError::conflict(format!(
                        "world {} must be saved first",
                        edit.world
                    )));
                }
            }
            self.store
                .delete(StorageActor::System, "journal", &key)
                .await?;
            deleted += 1;
        }
        Ok(deleted)
    }
    /// All keys, or an error instead of an incomplete list.
    async fn keys(&self, ns: &str) -> ComfortResult<Vec<String>> {
        let keys = self.store.list_keys(ns, "", MAX_KEYS).await?;
        if keys.len() >= MAX_KEYS {
            return Err(ComfortError::limit_exceeded(format!(
                "too many keys in {ns}"
            )));
        }
        Ok(keys)
    }
    /// Names of all stored worlds, up to `limit`.
    pub async fn list_worlds(&self, limit: usize) -> ComfortResult<Vec<WorldId>> {
        self.keys("world")
            .await?
            .iter()
            .filter(|key| !key.contains('#'))
            .take(limit)
            .map(WorldId::parse)
            .collect()
    }
    /// [`Self::recover`] for stores without journaled tile edits.
    pub async fn load_economy(
        &self,
        currencies: CurrencyRegistry,
        catalog: &ItemCatalog,
    ) -> ComfortResult<Economy> {
        let recovered = self.recover(currencies, catalog).await?;
        if !recovered.edits.is_empty() {
            return Err(ComfortError::conflict("worlds need recovery too"));
        }
        Ok(recovered.economy)
    }
    /// Loads the snapshot, applies the journal and verifies the result.
    pub async fn recover(
        &self,
        currencies: CurrencyRegistry,
        catalog: &ItemCatalog,
    ) -> ComfortResult<Recovered> {
        let mut economy: Economy = match self.get("economy", "state").await? {
            Some((bytes, ..)) => ECONOMY.decode(&bytes)?,
            None => Economy::default(),
        };
        let mut edits: BTreeMap<WorldId, Vec<WorldEdit>> = BTreeMap::new();
        let mut last = None;
        // Entries before the snapshot can still hold edits of an older world.
        // They are read by number, because a list of keys has a maximum length.
        let first = self.store.list_keys("journal", "", 1).await?;
        let first = first.first().and_then(|key| key.parse::<u64>().ok());
        for sequence in first.unwrap_or(u64::MAX)..=economy.revision() {
            let key = journal_key(sequence);
            if let Some((bytes, _)) = self.store.get("journal", &key).await? {
                for edit in JOURNAL.decode::<JournalEntry>(&bytes)?.worlds {
                    edits.entry(edit.world.clone()).or_default().push(edit);
                }
            }
        }
        while let Some((bytes, _)) = self
            .store
            .get("journal", &journal_key(economy.revision() + 1))
            .await?
        {
            let entry = JOURNAL.decode::<JournalEntry>(&bytes)?;
            for edit in &entry.worlds {
                let list = edits.entry(edit.world.clone()).or_default();
                list.push(edit.clone());
            }
            economy.replay(entry.clone())?;
            last = Some(entry);
        }
        Ok(Recovered {
            economy: economy.restore(currencies, catalog)?,
            edits,
            last,
        })
    }

    pub async fn save_permissions(
        &self,
        permissions: &Permissions,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&PERMISSIONS, "state", permissions.data(), expected)
            .await
    }
    /// Verified, or `None` if nothing was stored yet.
    pub async fn load_permissions(&self) -> ComfortResult<Option<(Permissions, Version)>> {
        let Some((data, version)) = self.load_document(&PERMISSIONS, "state").await? else {
            return Ok(None);
        };
        Ok(Some((Permissions::restore(data)?, version)))
    }
    /// Stores a new auction. Offer it to players only after this succeeded.
    pub async fn create_auction(&self, auction: Auction) -> ComfortResult<StoredAuction> {
        let version = self
            .save_document(&AUCTION, auction.id(), &auction, Version::NEW)
            .await?;
        Ok(StoredAuction { auction, version })
    }
    /// Commits a step of an auction. The step is stored before its payment, so a
    /// crash between the two is resolved by [`Self::load_auctions`].
    ///
    /// A step that cannot be paid changes nothing. After a storage error the
    /// auction refuses further steps until everything is recovered again.
    pub async fn commit_auction(
        &self,
        economy: &mut Economy,
        catalog: &ItemCatalog,
        stored: &mut StoredAuction,
        step: AuctionStep,
        now: u64,
    ) -> ComfortResult<Receipt> {
        let prepared = economy.prepare(catalog, step.transaction.clone(), now)?;
        stored.auction.begin(&step)?;
        stored.version = self
            .save_document(
                &AUCTION,
                stored.auction.id(),
                &stored.auction,
                stored.version,
            )
            .await?;
        let receipt = self
            .commit(economy, prepared)
            .await?
            .ok_or_else(|| ComfortError::internal("transaction without receipt"))?;
        // Stored with the next step. Until then the receipt proves this one.
        stored.auction.confirm(step, &receipt)?;
        Ok(receipt)
    }
    /// All stored auctions, including settled ones that were not deleted.
    /// `economy` must come from [`Self::recover`] on the same store.
    pub async fn load_auctions(&self, economy: &Economy) -> ComfortResult<Vec<StoredAuction>> {
        let mut auctions = Vec::new();
        for id in self.keys(AUCTION.kind).await? {
            if id.contains('#') {
                continue;
            }
            let Some((mut auction, version)) = self.load_document::<Auction>(&AUCTION, &id).await?
            else {
                continue;
            };
            if auction.id() != id {
                return Err(ComfortError::storage("record belongs to another auction"));
            }
            auction.resolve(economy)?;
            auctions.push(StoredAuction { auction, version });
        }
        Ok(auctions)
    }
    /// Moves old receipts out of the economy into their own record and returns how
    /// many. Receipts of stored auctions stay until [`Self::delete_auction`], since
    /// those records rely on them even after the end. Safe to interrupt and repeat at any point.
    pub async fn archive_receipts(
        &self,
        economy: &mut Economy,
        keep: usize,
    ) -> ComfortResult<usize> {
        let mut pins = ReceiptPins::none();
        // Includes steps that were stored but not confirmed.
        for auction in self.load_auctions(economy).await? {
            pins.pin(auction.receipt_prefix());
        }
        let mut next = economy.clone();
        let gone = next.archive(keep, &pins);
        let Some(first) = gone.first() else {
            return Ok(0);
        };
        // An interrupted attempt left the same record or a shorter one.
        let key = format!("{:020}", first.id.get());
        let old = self.head(ARCHIVE.kind, &key).await?;
        let expected = old.map_or(Version::NEW, |(_, v)| v);
        self.save_document(&ARCHIVE, &key, &gone, expected).await?;
        self.snapshot_economy(&next).await?;
        *economy = next;
        Ok(gone.len())
    }
    /// Archived receipts, oldest first.
    pub async fn load_archive(&self) -> ComfortResult<Vec<Receipt>> {
        let mut all: BTreeMap<_, Receipt> = BTreeMap::new();
        for key in self.keys(ARCHIVE.kind).await? {
            if key.contains('#') {
                continue;
            }
            if let Some((part, _)) = self.load_document::<Vec<Receipt>>(&ARCHIVE, &key).await? {
                all.extend(part.into_iter().map(|r| (r.id, r)));
            }
        }
        Ok(all.into_values().collect())
    }
    /// Goods for sale at fixed prices, by offer ID.
    pub async fn save_offers(
        &self,
        offers: &BTreeMap<String, Offer>,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&OFFERS, "all", offers, expected).await
    }
    pub async fn load_offers(&self) -> ComfortResult<(BTreeMap<String, Offer>, Version)> {
        let found = self.load_document(&OFFERS, "all").await?;
        Ok(found.unwrap_or((BTreeMap::new(), Version::NEW)))
    }
    pub async fn save_relations(
        &self,
        relations: &Relations,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&RELATIONS, "all", relations, expected)
            .await
    }
    pub async fn load_relations(&self) -> ComfortResult<(Relations, Version)> {
        let found = self.load_document(&RELATIONS, "all").await?;
        Ok(found.unwrap_or((Relations::default(), Version::NEW)))
    }
    pub async fn save_groups(&self, groups: &Groups, expected: Version) -> ComfortResult<Version> {
        self.save_document(&GROUPS, "all", groups, expected).await
    }
    pub async fn load_groups(&self) -> ComfortResult<(Groups, Version)> {
        let found = self.load_document(&GROUPS, "all").await?;
        Ok(found.unwrap_or((Groups::default(), Version::NEW)))
    }
    pub async fn save_guild_league(
        &self,
        league: &GuildLeague,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&GUILD_LEAGUE, "all", league, expected)
            .await
    }
    pub async fn load_guild_league(&self) -> ComfortResult<(GuildLeague, Version)> {
        let found = self.load_document(&GUILD_LEAGUE, "all").await?;
        Ok(found.unwrap_or((GuildLeague::default(), Version::NEW)))
    }
    pub async fn save_calendar(
        &self,
        calendar: &Calendar,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&CALENDAR, "all", calendar, expected)
            .await
    }
    pub async fn load_calendar(&self) -> ComfortResult<(Calendar, Version)> {
        let found = self.load_document(&CALENDAR, "all").await?;
        Ok(found.unwrap_or((Calendar::default(), Version::NEW)))
    }
    pub async fn save_progress(
        &self,
        progress: &Progress,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&PROGRESS, "all", progress, expected)
            .await
    }
    pub async fn load_progress(&self) -> ComfortResult<(Progress, Version)> {
        let found = self.load_document(&PROGRESS, "all").await?;
        Ok(found.unwrap_or((Progress::default(), Version::NEW)))
    }
    pub async fn save_quests(
        &self,
        quests: &QuestLogs,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&QUESTS, "all", quests, expected).await
    }
    pub async fn load_quests(&self) -> ComfortResult<(QuestLogs, Version)> {
        let found = self.load_document(&QUESTS, "all").await?;
        Ok(found.unwrap_or((QuestLogs::default(), Version::NEW)))
    }
    pub async fn save_collections(
        &self,
        collections: &Collections,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&COLLECTIONS, "all", collections, expected)
            .await
    }
    pub async fn load_collections(&self) -> ComfortResult<(Collections, Version)> {
        let found = self.load_document(&COLLECTIONS, "all").await?;
        Ok(found.unwrap_or((Collections::default(), Version::NEW)))
    }
    pub async fn save_looks(&self, looks: &Looks, expected: Version) -> ComfortResult<Version> {
        self.save_document(&LOOKS, "all", looks, expected).await
    }
    pub async fn load_looks(&self) -> ComfortResult<(Looks, Version)> {
        let found = self.load_document(&LOOKS, "all").await?;
        Ok(found.unwrap_or((Looks::default(), Version::NEW)))
    }
    pub async fn save_kennels(
        &self,
        kennels: &Kennels,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&KENNELS, "all", kennels, expected).await
    }
    pub async fn load_kennels(&self) -> ComfortResult<(Kennels, Version)> {
        let found = self.load_document(&KENNELS, "all").await?;
        Ok(found.unwrap_or((Kennels::default(), Version::NEW)))
    }
    pub async fn save_moderation(
        &self,
        moderation: &Moderation,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.save_document(&MODERATION, "all", moderation, expected)
            .await
    }
    pub async fn load_moderation(&self) -> ComfortResult<(Moderation, Version)> {
        let found = self.load_document(&MODERATION, "all").await?;
        Ok(found.unwrap_or((Moderation::default(), Version::NEW)))
    }
    /// Removes a settled auction. Its receipts remain, so its ID stays used.
    pub async fn delete_auction(&self, stored: &StoredAuction) -> ComfortResult<()> {
        if !stored.is_settled() {
            return Err(ComfortError::conflict("the auction is not settled"));
        }
        let (ns, id) = (AUCTION.kind, stored.id());
        let head = self.head(ns, id).await?;
        self.store.delete(StorageActor::System, ns, id).await?;
        if let Some((head, _)) = head {
            for i in 0..head.parts {
                // Unreachable without the head, so a failure here is harmless.
                let _ = self
                    .store
                    .delete(StorageActor::System, ns, &part_name(id, head.generation, i))
                    .await;
            }
        }
        Ok(())
    }
    /// Small documents such as social data.
    pub async fn save_document<T: Serialize>(
        &self,
        schema: &Schema,
        key: &str,
        data: &T,
        expected: Version,
    ) -> ComfortResult<Version> {
        self.put(schema.kind, key, &schema.encode(data)?, 0, expected)
            .await
    }
    pub async fn load_document<T: serde::de::DeserializeOwned>(
        &self,
        schema: &Schema,
        key: &str,
    ) -> ComfortResult<Option<(T, Version)>> {
        let Some((bytes, _, version)) = self.get(schema.kind, key).await? else {
            return Ok(None);
        };
        Ok(Some((schema.decode(&bytes)?, version)))
    }
}

fn part_name(key: &str, generation: u64, part: u32) -> String {
    format!("{key}#{generation}.{part}")
}
fn journal_key(sequence: u64) -> String {
    format!("{sequence:020}")
}
