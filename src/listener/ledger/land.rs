//! Who may change a world. Checks and changes happen under the ledger's lock on
//! the durable copy, so a revoked right is gone for the very next action.
use super::*;
use crate::base::TileRect;
use crate::permissions::AccessList;
use crate::worlds::editing::Shape;
use crate::worlds::{Policy, PolicyRecord, WorldSettings};

const MAX_FILL: usize = 64;

/// Place and new content of a tile.
type Changed = (u32, u32, TileCell);

/// Copy for display. Decisions are never made from it.
pub(in crate::listener) struct Land {
    pub access: AccessList,
    pub settings: WorldSettings,
    pub audit: Vec<PolicyRecord>,
}

impl Ledger {
    pub async fn land(&self, id: &WorldId) -> Option<Land> {
        // Edits of tiles change nothing here, so they need not be stored first.
        let state = self.state.lock().await;
        let world = &state.worlds.get(id)?.world;
        Some(Land {
            access: world.access().clone(),
            settings: world.settings().clone(),
            audit: world.audit().to_vec(),
        })
    }

    /// [`Self::manage_later`] and [`Self::store_edits`].
    #[cfg(test)]
    pub async fn manage(
        &self,
        actor: AccountId,
        id: &WorldId,
        change: Policy,
    ) -> ComfortResult<PolicyRecord> {
        let (record, ticket) = self.manage_later(actor, id, change).await?;
        self.stored(Some(ticket)).await.map(|()| record)
    }

    /// Changes access or settings for a player. Applies to the very next action.
    /// Returns the audit entry and the number of the batch that stores both.
    pub async fn manage_later(
        &self,
        actor: AccountId,
        id: &WorldId,
        change: Policy,
    ) -> ComfortResult<(PolicyRecord, u64)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let live = state
            .worlds
            .get(id)
            .ok_or_else(|| ComfortError::not_found("live world"))?;
        let edit = live.world.stage_policy(actor, change, now_ms())?;
        let nothing = state.economy.containers().begin();
        let prepared = state.economy.prepare_terrain(nothing, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let world = &mut state.worlds.get_mut(id).expect("checked above").world;
        world.apply_edit(&edit)?;
        let record = world.audit().last().cloned();
        let record = record.ok_or_else(|| ComfortError::internal("audit entry"))?;
        Ok((record, ticket))
    }

    /// Fills open tiles of a rectangle from the player's bag, or clears blocks into
    /// it. Everything happens or nothing. Needs building rights on every tile, so
    /// it never works in worlds without an owner. `keep` protects single tiles.
    /// Returns the changed tiles and the number of the batch that stores them.
    pub async fn fill_later(
        &self,
        account: AccountId,
        id: &WorldId,
        rect: TileRect,
        block: Option<u16>,
        keep: impl Fn(u32, u32) -> bool,
    ) -> ComfortResult<(Vec<Changed>, u64)> {
        if rect.area() > MAX_FILL as u64 {
            return Err(ComfortError::limit_exceeded("at most 64 tiles at once"));
        }
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let live = state.worlds.get(id);
        let world = &live
            .ok_or_else(|| ComfortError::not_found("live world"))?
            .world;
        let containers = state.economy.containers();
        let (mut items, mut tx) = (containers.begin(), world.begin(MAX_FILL));
        let mut changed = Vec::new();
        let filled = Shape::Rectangle { rect, filled: true };
        for p in filled.tiles(world.dimensions().rect()) {
            let (x, y) = (p.x as u32, p.y as u32);
            let Some(old) = world.tile(p).filter(|_| !keep(x, y)) else {
                continue;
            };
            let cell = match (block, old.fg.0) {
                (Some(raw), 0) => {
                    items.remove(containers, bag, item(raw.into()), 1)?;
                    TileCell::solid(item(raw.into()))
                }
                (None, raw @ (2 | 10)) => {
                    let stack = ItemStack::new(item(raw.into()), 1);
                    items.add(containers, &self.catalog, bag, stack)?;
                    TileCell::AIR
                }
                _ => continue,
            };
            let cell = TileCell {
                bg_raw: old.bg.0,
                ..cell
            };
            tx.set(world, p, comfort_world::tile(cell)?)?;
            changed.push((x, y, cell));
        }
        let edit = world.stage(&tx, Authority::Player(account))?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        Self::check_bags(&prepared)?;
        let ticket = self.absorb(state, prepared)?;
        let world = &mut state.worlds.get_mut(id).expect("checked above").world;
        world.apply_edit(&edit)?;
        Ok((changed, ticket))
    }

    /// [`Self::fill_later`] and [`Self::store_edits`].
    #[cfg(test)]
    pub async fn fill(
        &self,
        account: AccountId,
        id: &WorldId,
        rect: TileRect,
        block: Option<u16>,
        keep: impl Fn(u32, u32) -> bool,
    ) -> ComfortResult<Vec<Changed>> {
        let (changed, ticket) = self.fill_later(account, id, rect, block, keep).await?;
        self.stored(Some(ticket)).await.map(|()| changed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{who, Dir, Faulty};
    use super::*;
    use crate::permissions::{Access, AccessChange};
    use comfort::prelude::{ComfortConfig, ComfortEngine};
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    fn role(target: u64, level: Access) -> Policy {
        let target = who(target);
        Policy::Access(AccessChange::SetLevel { target, level })
    }
    fn right(target: u64, action: WorldAction, allowed: Option<bool>) -> Policy {
        Policy::Access(AccessChange::SetRight {
            target: who(target),
            action,
            allowed,
        })
    }
    async fn enter(ledger: &Ledger, name: &str, owner: Option<u64>) -> ComfortResult<WorldId> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse(name)?;
        ledger
            .enter(engine.state_mut(), &id, owner.map(who))
            .await?;
        Ok(id)
    }
    /// Places and digs a block high in the air. Tells which of both was refused.
    async fn build(ledger: &Ledger, n: u64, id: &WorldId, x: u32) -> (bool, bool) {
        let a = who(n);
        let bag = ledger.bag(a).await.unwrap().0;
        let dirt = bag.iter().find(|(i, _)| *i == 2).map_or(0, |(_, n)| *n);
        assert!(dirt > 0, "account {n} needs dirt");
        let with = |n: u16| {
            let mut bag = bag.clone();
            bag.retain(|(i, k)| *i != 2 || (*k != 0 && n > 0));
            if let Some(row) = bag.iter_mut().find(|(i, _)| *i == 2) {
                row.1 = n;
            }
            bag
        };
        let set = |cell, after| async move { ledger.edit(a, id, (x, 0), cell, &after).await };
        let allowed = |r: ComfortResult<()>| match r {
            Ok(()) => true,
            Err(e) => {
                assert_eq!(e.kind(), comfort::prelude::ErrorKind::Forbidden, "{e}");
                false
            }
        };
        let placed = allowed(set(TileCell::solid(item(2)), with(dirt - 1)).await);
        let held = dirt - u16::from(placed);
        let dug = placed && allowed(set(TileCell::AIR, with(held + 1)).await);
        (placed, dug)
    }
    async fn dirt(ledger: &Ledger, accounts: u64) {
        for n in 1..=accounts {
            let order = super::super::tests::order(n, 10, 0, 1);
            ledger.purchase(who(n), order).await.unwrap();
        }
    }

    #[tokio::test]
    async fn only_listed_players_build_and_revocation_is_immediate() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        dirt(&ledger, 5).await;
        let id = enter(&ledger, "MINE", Some(1)).await?;
        let (yes, no) = ((true, true), (false, false));
        assert_eq!(build(&ledger, 1, &id, 0).await, yes);
        assert_eq!(build(&ledger, 2, &id, 0).await, no);
        // Nobody can grant themselves anything.
        for actor in [2, 3] {
            for change in [
                role(actor, Access::Build),
                role(1, Access::None),
                Policy::Access(AccessChange::Transfer { to: who(actor) }),
                Policy::Access(AccessChange::SetPublic {
                    level: Access::Build,
                }),
                Policy::Settings(WorldSettings::default()),
            ] {
                assert!(ledger.manage(who(actor), &id, change).await.is_err());
            }
        }
        ledger.manage(who(1), &id, role(2, Access::Build)).await?;
        assert_eq!(build(&ledger, 2, &id, 0).await, yes);
        ledger
            .manage(who(1), &id, right(2, WorldAction::Break, Some(false)))
            .await?;
        assert_eq!(build(&ledger, 2, &id, 0).await, (true, false));
        ledger.manage(who(1), &id, role(2, Access::Visit)).await?;
        assert_eq!(build(&ledger, 2, &id, 1).await, no);
        // Open for all, but a listed visitor stays a visitor.
        let public = |level| Policy::Access(AccessChange::SetPublic { level });
        ledger.manage(who(1), &id, public(Access::Build)).await?;
        assert_eq!(build(&ledger, 3, &id, 2).await, yes);
        assert_eq!(build(&ledger, 2, &id, 2).await, no);
        ledger.manage(who(1), &id, public(Access::Visit)).await?;
        assert_eq!(build(&ledger, 3, &id, 2).await, no);
        // A new owner has everything, the previous one nothing.
        let give = Policy::Access(AccessChange::Transfer { to: who(4) });
        ledger.manage(who(1), &id, give).await?;
        assert_eq!(build(&ledger, 1, &id, 3).await, no);
        assert_eq!(build(&ledger, 4, &id, 3).await, yes);
        assert!(ledger
            .manage(who(1), &id, role(1, Access::Build))
            .await
            .is_err());
        // Everything is known again after a crash, including who did it.
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        let land = ledger.land(&id).await.unwrap();
        assert_eq!(land.access.owner(), Some(who(4)));
        let numbers: Vec<_> = land.audit.iter().map(|r| r.number).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6]);
        assert!(land.audit.iter().all(|r| r.actor == who(1)));
        assert_eq!(build(&ledger, 1, &id, 4).await, no);
        ledger.close().await?;
        let report = inspect(&super::database::file(&dir.0)).await?;
        assert!(report.contains("policy 6") && report.contains("Transfer"));
        Ok(())
    }

    #[tokio::test]
    async fn unowned_worlds_are_open_and_owned_ones_protected_by_default() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        dirt(&ledger, 2).await;
        let shared = enter(&ledger, "REEF", None).await?;
        assert_eq!(build(&ledger, 2, &shared, 0).await, (true, true));
        let change = role(2, Access::Build);
        assert!(ledger
            .manage(who(1), &shared, change.clone())
            .await
            .is_err());
        // Protected without any option, also after a restart and after a crash.
        let id = enter(&ledger, "MINE", Some(1)).await?;
        assert_eq!(build(&ledger, 2, &id, 0).await, (false, false));
        ledger.manage(who(1), &id, change).await?;
        ledger.close().await?;
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(build(&ledger, 2, &id, 0).await, (true, true));
        ledger.manage(who(1), &id, role(2, Access::Visit)).await?;
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(build(&ledger, 2, &id, 0).await, (false, false));
        assert_eq!(build(&ledger, 1, &id, 0).await, (true, true));
        Ok(())
    }

    #[tokio::test]
    async fn concurrent_changes_are_applied_one_after_another() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = std::sync::Arc::new(dir.open_with(Options::default()).await);
        dirt(&ledger, 3).await;
        let id = enter(&ledger, "MINE", Some(1)).await?;
        ledger.manage(who(1), &id, role(2, Access::Manage)).await?;
        // The owner demotes an administrator who is promoting others.
        let mut tasks = Vec::new();
        for n in 10..60 {
            let (ledger, id) = (ledger.clone(), id.clone());
            tasks.push(tokio::spawn(async move {
                if n == 35 {
                    let demote = role(2, Access::Visit);
                    ledger.manage(who(1), &id, demote).await.unwrap();
                    return false;
                }
                let add = role(n, Access::Build);
                ledger.manage(who(2), &id, add).await.is_ok()
            }));
        }
        let mut accepted = 0;
        for t in tasks {
            accepted += usize::from(t.await.unwrap());
        }
        let land = ledger.land(&id).await.unwrap();
        assert_eq!(land.access.members().count(), accepted + 1);
        assert_eq!(land.audit.len(), accepted + 2);
        let demoted = land
            .audit
            .iter()
            .position(|r| r.change == role(2, Access::Visit))
            .unwrap();
        // Nothing the administrator did was accepted after the demotion.
        assert_eq!(demoted, land.audit.len() - 1);
        assert!(!land.access.allows(who(2), WorldAction::ManageAccess));
        Ok(())
    }

    #[tokio::test]
    async fn a_lost_reply_keeps_rights_and_log_in_step() -> ComfortResult<()> {
        let store = Faulty(
            WalStorage::in_memory(),
            AtomicU8::new(0),
            Default::default(),
        );
        let ledger = Ledger::start(Backend::Faulty(Box::new(store)), Options::default()).await?;
        let fault = |n| match &*ledger.backend {
            Backend::Faulty(f) => f.1.store(n, Relaxed),
            _ => unreachable!(),
        };
        let id = enter(&ledger, "MINE", Some(1)).await?;
        fault(1);
        assert!(ledger
            .manage(who(1), &id, role(2, Access::Build))
            .await
            .is_err());
        let land = ledger.land(&id).await.unwrap();
        assert!(land.audit.is_empty() && !land.access.allows(who(2), WorldAction::Place));
        fault(2);
        ledger.manage(who(1), &id, role(2, Access::Build)).await?;
        let land = ledger.land(&id).await.unwrap();
        assert!(land.audit.len() == 1 && land.access.allows(who(2), WorldAction::Place));
        // With an unknown outcome nothing more is accepted, building included.
        fault(3);
        assert!(ledger
            .manage(who(1), &id, role(2, Access::Visit))
            .await
            .is_err());
        fault(0);
        assert!(ledger
            .manage(who(1), &id, role(3, Access::Build))
            .await
            .is_err());
        Ok(())
    }

    #[tokio::test]
    async fn filling_moves_items_and_needs_rights_everywhere() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        dirt(&ledger, 2).await;
        let id = enter(&ledger, "MINE", Some(1)).await?;
        let shared = enter(&ledger, "REEF", None).await?;
        let rect = |w, h| TileRect::new(TilePos::new(0, 0), w, h);
        let held = |bag: Bag| bag.iter().find(|(i, _)| *i == 2).map_or(0, |(_, n)| *n);
        let never = |_: u32, _: u32| false;
        assert!(ledger
            .fill(who(2), &id, rect(3, 1), Some(2), never)
            .await
            .is_err());
        assert!(ledger
            .fill(who(1), &shared, rect(3, 1), Some(2), never)
            .await
            .is_err());
        assert!(ledger
            .fill(who(1), &id, rect(11, 1), Some(2), never)
            .await
            .is_err());
        assert!(ledger
            .fill(who(1), &id, rect(13, 5), Some(2), never)
            .await
            .is_err());
        assert_eq!(held(ledger.bag(who(1)).await?.0), 10);
        let done = ledger
            .fill(who(1), &id, rect(4, 2), Some(2), |x, _| x == 3)
            .await?;
        assert_eq!((done.len(), held(ledger.bag(who(1)).await?.0)), (6, 4));
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        let done = ledger.fill(who(1), &id, rect(4, 2), None, never).await?;
        assert_eq!((done.len(), held(ledger.bag(who(1)).await?.0)), (6, 10));
        assert!(ledger
            .fill(who(1), &id, rect(4, 2), None, never)
            .await
            .is_err());
        Ok(())
    }

    #[tokio::test]
    async fn the_log_is_bounded_and_shows_gaps() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = enter(&ledger, "MINE", Some(1)).await?;
        let total = World::MAX_AUDIT as u64 + 5;
        for n in 0..total {
            let level = if n % 2 == 0 {
                Access::Build
            } else {
                Access::Visit
            };
            ledger.manage(who(1), &id, role(2, level)).await?;
        }
        ledger.close().await?;
        drop(ledger);
        let land = dir
            .open_with(Options::default())
            .await
            .land(&id)
            .await
            .unwrap();
        assert_eq!(land.audit.len(), World::MAX_AUDIT);
        assert_eq!(
            (land.audit[0].number, land.audit.last().unwrap().number),
            (6, total)
        );
        Ok(())
    }
}
