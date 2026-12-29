//! Gameplay packets are interpreted only after admission and Shield checks.
use super::*;
use crate::{building, logon, protocol::Payload};
use std::collections::BTreeSet;

pub(super) const TILE_SIZE: usize = 117;

fn notice(text: &str) -> Arc<[u8]> {
    logon::console(text).into()
}
fn storage_error() -> ComfortError {
    ComfortError::validation("inventory unavailable")
}

pub(super) fn tile_frame(x: u32, y: u32, cell: TileCell) -> [u8; TILE_SIZE] {
    let mut update = [0u8; TILE_SIZE];
    update[0] = 4;
    update[4] = 5;
    update[16] = 8;
    update[48..52].copy_from_slice(&x.to_le_bytes());
    update[52..56].copy_from_slice(&y.to_le_bytes());
    update[60..62].copy_from_slice(&(cell.fg_raw as u16).to_le_bytes());
    update[62..64].copy_from_slice(&cell.bg_raw.to_le_bytes());
    update
}

/// A change that is in memory but not stored yet. Clients hear of it only afterwards.
pub(super) struct Unconfirmed {
    /// Number of the batch it is stored with.
    pub ticket: u64,
    /// Whoever made the change and gets the answer.
    pub account: AccountId,
    pub change: Change,
}

pub(super) enum Change {
    Tile {
        world: WorldId,
        place: (u32, u32),
        frame: [u8; TILE_SIZE],
    },
    Purchase {
        credits: i32,
        message: String,
    },
    Rights(Rights),
    /// Only an answer, for example to a command that changed many tiles.
    Answer(String),
}

/// What follows from a change of access or settings.
pub(super) struct Rights {
    pub world: WorldId,
    pub listed: Option<bool>,
    pub owner: Option<AccountId>,
    /// Another player to be told.
    pub tell: Option<(AccountId, String)>,
    pub answer: String,
}

pub(super) fn snapshot(inv: &Inventory) -> ComfortResult<store::Bag> {
    let mut bag = Vec::new();
    for stack in inv.slots().iter().flatten() {
        let raw = stack.item_id.get();
        if !matches!(raw, 2 | 10 | 18 | 32) || inv.count_of(stack.item_id) > 200 {
            return Err(storage_error());
        }
        bag.push((raw as u16, stack.count));
    }
    Ok(bag)
}

impl Connections {
    pub(super) async fn dispatch(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        action: u8,
        i: usize,
        wire: &[u8],
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        if action == 3 && self.active[i] && self.native_logon.is_some() {
            let peer = self.peers[i].ok_or_else(storage_error)?;
            let (account, payload) = self.gate.receive(peer, 0, wire)?;
            if let Payload::Text(_, text) = &payload {
                if self.native_spawned[i] && self.writers[i] == Some(account) {
                    let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                    let editor = &mut self.dialogs[i];
                    let reply = if self.toolkit_dialogs {
                        let now = tick.saturating_mul(1000) / hz;
                        editor.handle_toolkit(peer.session()?, text, now)?
                    } else {
                        editor.handle(text, tick, hz)?
                    };
                    if let Some(unsaved) = editor.unsaved.take() {
                        self.save_personal(
                            store,
                            account,
                            personal::Personal::Style(Box::new(unsaved)),
                        );
                    }
                    if let Some(reply) = reply {
                        return Ok(reply);
                    }
                }
                // Checkpoints are handled with movement, because they need its rules.
                if let Some(line) = dialogs::command(text).filter(|l| {
                    self.hub.listens()
                        && self.native_spawned[i]
                        && self.writers[i] == Some(account)
                        && !matches!(*l, "/checkpoint" | "/receipts")
                }) {
                    // Mutes outlive the process, so this is the time of day.
                    let now = ledger::now_ms();
                    return self.typed(store, state, i, account, line, now).await;
                }
                if self.native_spawned[i]
                    && self.writers[i] == Some(account)
                    && (shop::handles(text) || dialogs::command(text) == Some("/receipts"))
                {
                    let player = self.gate.player_id(peer).ok_or_else(storage_error)?;
                    if dialogs::command(text) == Some("/receipts") {
                        let body = self.shops[i].history.summary();
                        return Ok(self.dialogs[i].style.panel("Recent purchases", &body, 32));
                    }
                    return self.shops[i]
                        .request(
                            store,
                            self.ledger.as_ref().map(|l| (l, &mut self.unconfirmed)),
                            state,
                            account,
                            player,
                            text,
                            tick,
                        )
                        .await;
                }
            }
            match payload {
                Payload::Text(_, text)
                    if !self.native_spawned[i]
                        && text.lines().any(|l| l == "action|join_request") =>
                {
                    // Serialize entry with saves. Never permit two writers for an account.
                    if self.writers.contains(&Some(account)) {
                        return Ok(logon::failed_entry().into());
                    }
                    (self.entering, self.shops[i].credits, self.shops[i].history) = match &self
                        .ledger
                    {
                        Some(ledger) => {
                            let id = destination(text);
                            if let Some(id) = id.filter(|id| self.directory.allowed(id, account)) {
                                if self.hub.features.permissions
                                    && self.is_full(ledger, state, &id, account).await
                                {
                                    self.hub.counts.refused_entries += 1;
                                    return Ok(logon::failed_entry().into());
                                }
                                let owner = (!Directory::public(&id)).then_some(account);
                                if !ledger.knows(&id).await {
                                    return Ok(self.await_world(state, i, id, owner, wire).await);
                                }
                                ledger.enter(state, &id, owner).await?;
                                self.directory.entered(id, account);
                            }
                            match ledger.bag(account).await {
                                Ok(found) => found,
                                Err(_) => return Ok(logon::failed_entry().into()),
                            }
                        }
                        None => store.bag(account).await.map_err(|_| storage_error())?,
                    };
                    self.dialogs[i].style = self.styles[i].clone();
                    let result = self.event(state, action, i, wire, tick);
                    self.entering.clear();
                    if result.is_ok() && self.native_spawned[i] {
                        self.writers[i] = Some(account);
                    }
                    return result;
                }
                Payload::Update { header, extra } if self.native_spawned[i] && header[0] == 3 => {
                    if !extra.is_empty()
                        || header[12] & 8 != 0
                        || self.writers[i] != Some(account)
                        || tick < self.tool_after[i]
                    {
                        return Ok(Arc::from([]));
                    }
                    self.tool_after[i] = tick.saturating_add(
                        u64::from(state.config.engine.tick_rate_hz)
                            .div_ceil(6)
                            .max(1),
                    );
                    let id = self.gate.player_id(peer).ok_or_else(storage_error)?;
                    let result = use_tool(
                        store,
                        self.ledger.as_ref().map(|l| (l, &mut self.unconfirmed)),
                        state,
                        account,
                        id,
                        header,
                        &self.dialogs[i].style,
                    )
                    .await;
                    // Only the ledger refuses with this kind, before any change.
                    return match result {
                        Err(e) if e.kind() == ErrorKind::RateLimited => Ok(notice(e.message())),
                        Err(e) if e.kind() == ErrorKind::Forbidden => {
                            self.hub.counts.denied_edits += 1;
                            Ok(notice("You may not do this in this world."))
                        }
                        other => other,
                    };
                }
                _ => {}
            }
        }
        self.event(state, action, i, wire, tick)
    }

    /// Tells players about changes once they are stored: edits to everyone in the
    /// world, the rest to whoever is concerned. Changes that could not be stored are
    /// taken back. The others wait for the next call.
    pub(super) async fn confirm_edits(&mut self, state: &mut EngineState) {
        let Some(ledger) = self
            .ledger
            .as_ref()
            .filter(|_| !self.unconfirmed.is_empty())
        else {
            return;
        };
        let (decided, lost) = ledger.progress().await;
        let uncertain = !lost.is_empty() && ledger.is_uncertain().await;
        let (edits, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.unconfirmed)
            .into_iter()
            .partition(|e| e.ticket < decided);
        let pending: BTreeSet<_> = waiting.iter().map(|e| e.account).collect();
        self.unconfirmed = waiting;
        let (mut shown, mut answers) = (Vec::new(), Vec::new());
        let (mut stored, mut failed) = (BTreeSet::new(), BTreeSet::new());
        for Unconfirmed {
            ticket,
            account,
            change,
        } in edits
        {
            let kept = !lost.contains(&ticket);
            match change {
                Change::Tile {
                    world,
                    place,
                    mut frame,
                } => {
                    if kept {
                        stored.insert(account);
                    } else {
                        let cell = ledger.tile(&world, place).await;
                        if let (Some(cell), Some(map)) = (cell, state.worlds.get_mut(&world)) {
                            let _ = map.set_tile(place.0, place.1, cell);
                            // Someone may have entered in between and seen it.
                            frame = tile_frame(place.0, place.1, cell);
                        }
                    }
                    shown.push((world, frame));
                }
                change if kept => {
                    if matches!(change, Change::Purchase { .. }) {
                        stored.insert(account);
                    }
                    answers.push((account, change));
                }
                Change::Purchase { .. } => {
                    let text = "The purchase could not be confirmed. Try later.";
                    if let Some(i) = self.slot_of(account) {
                        self.hub.push(1 << i, logon::purchase_result(text));
                    }
                }
                Change::Rights(_) | Change::Answer(_) => {}
            }
            if !kept {
                failed.insert(account);
            }
        }
        for (world, frame) in &shown {
            self.show(state, world, frame);
        }
        for account in stored.difference(&failed) {
            // The bag already includes edits that are not stored yet. It is shown
            // together with the last of them.
            if pending.contains(account) {
                continue;
            }
            let slot = self.slot_of(*account);
            let bag = slot
                .and_then(|i| self.here(state, i))
                .and_then(|(player, _)| state.players.get(&player))
                .and_then(|p| logon::inventory_frame(&p.inventory).ok());
            if let (Some(i), Some(frame)) = (slot, bag) {
                self.hub.push(1 << i, frame);
            }
        }
        for (account, change) in answers {
            match change {
                Change::Tile { .. } => {}
                Change::Purchase { credits, message } => {
                    if let Some(i) = self.slot_of(account) {
                        self.hub.push(1 << i, logon::credits(credits));
                        self.hub.push(1 << i, logon::purchase_result(&message));
                    }
                }
                Change::Rights(r) => {
                    if let Some(listed) = r.listed {
                        self.directory.set_listed(&r.world, listed);
                    }
                    if let Some(owner) = r.owner {
                        self.directory.set_owner(&r.world, owner);
                    }
                    if let Some((other, text)) = r.tell {
                        self.tell(other, &text);
                    }
                    self.tell(account, &r.answer);
                }
                Change::Answer(text) => self.tell(account, &text),
            }
        }
        if failed.is_empty() {
            return;
        }
        // Without an answer from the store, claiming a failure would be a guess.
        let text = match uncertain {
            true => "The server cannot tell whether this was saved. Please come back later.",
            false => "That could not be saved. Try later.",
        };
        for account in failed {
            if self.refresh(state, account).await.is_err() {
                eprintln!("qa inventory refresh failed");
            }
            self.tell(account, text);
        }
    }

    /// Whether a world has its owner's limit of players, or bans this one. The
    /// owner can always enter.
    async fn is_full(
        &self,
        ledger: &ledger::Ledger,
        state: &EngineState,
        id: &WorldId,
        account: AccountId,
    ) -> bool {
        let Some(land) = ledger.land(id).await else {
            return false;
        };
        let inside = state.players.values().filter(|p| p.world_id == *id).count();
        land.access.owner().is_some()
            && land.access.owner() != Some(account)
            && (inside >= usize::from(land.settings.max_players)
                || land.access.level(account) == crate::permissions::Access::None)
    }
}

async fn use_tool(
    store: &Store,
    ledger: Option<(&ledger::Ledger, &mut Vec<Unconfirmed>)>,
    state: &mut EngineState,
    account: AccountId,
    id: PlayerId,
    h: &[u8],
    style: &dialogs::Style,
) -> ComfortResult<Arc<[u8]>> {
    let word = |n: usize| u32::from_le_bytes(h[n..n + 4].try_into().unwrap());
    let (tool, x, y) = (word(20), word(44), word(48));
    let actor = state.players.get(&id).ok_or_else(storage_error)?;
    let world = state
        .worlds
        .get(&actor.world_id)
        .ok_or_else(storage_error)?;
    let Some(tile) = world.get_tile(x, y) else {
        return Ok(Arc::from([]));
    };
    if !building::within_reach(actor.body, x, y) {
        return Ok(notice("Out of reach."));
    }
    let Some(item) = ItemId::new(tool.into()) else {
        return Ok(Arc::from([]));
    };
    if actor.inventory.count_of(item) == 0 {
        return Ok(notice("Item unavailable."));
    }
    if tool == 32 {
        let label = match tile.fg_raw {
            0 => "Air",
            2 => "Dirt",
            4 => "Lava",
            6 => "EXIT",
            8 => "Bedrock",
            10 => "Rock",
            _ => "Block",
        };
        return Ok(style.panel(
            "Block inspector",
            &format!("{label} ({x}, {y}) - Background {}", tile.bg_raw),
            32,
        ));
    }
    let mut next = actor.inventory.clone();
    let mut replacement = match (tool, tile.fg_raw) {
        (18, 2 | 10) => {
            let block = ItemId::new(tile.fg_raw.into()).ok_or_else(storage_error)?;
            if next.count_of(block) >= 200 || next.try_add(&state.items, block, 1).is_err() {
                return Ok(notice("Inventory full."));
            }
            TileCell::AIR
        }
        (2 | 10, 0) => {
            if state
                .players
                .values()
                .any(|p| p.world_id == actor.world_id && building::overlaps(p.body, x, y))
            {
                return Ok(notice("Tile occupied."));
            }
            next.try_remove(item, 1)?;
            TileCell::solid(item)
        }
        _ => return Ok(notice("Cannot edit this tile.")),
    };
    if tile.flags.0 & TileFlags::PROTECTED.0 != 0
        || (x == world.width_tiles() / 2
            && world
                .get_tile(x, y + 1)
                .is_some_and(|t| t.fg_raw == terrain::EXIT))
    {
        return Ok(notice("Protected tile."));
    }
    replacement.bg_raw = tile.bg_raw;
    let update = tile_frame(x, y, replacement);
    let mut reply = logon::ordered_packets(&[&update, &logon::inventory_frame(&next)?]);
    let mut bag = snapshot(&next)?;
    match ledger {
        Some((ledger, unconfirmed)) => {
            bag.sort_unstable();
            let ticket = ledger
                .edit_later(account, &actor.world_id, (x, y), replacement, &bag)
                .await?;
            unconfirmed.push(Unconfirmed {
                ticket,
                account,
                change: Change::Tile {
                    world: actor.world_id.clone(),
                    place: (x, y),
                    frame: update,
                },
            });
            reply.clear();
        }
        None => store
            .save_bag(account, bag, None)
            .await
            .map_err(|_| storage_error())?,
    }
    state
        .worlds
        .get_mut(&actor.world_id)
        .ok_or_else(storage_error)?
        .set_tile(x, y, replacement)?;
    state
        .players
        .get_mut(&id)
        .ok_or_else(storage_error)?
        .inventory = next;
    Ok(reply.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejected_edits_and_failed_save_leave_world_and_inventory_unchanged() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("TEST42")?;
        let (x, y) = terrain::landing(state, &world)?.unwrap();
        let id = state.spawn_player(SessionId::new(1).unwrap(), world.clone(), x, y)?;
        player::equip(state, id)?;
        let point = Checkpoint::capture(state, id).unwrap();
        let (x, y) = (point.x, point.floor);
        let account = AccountId::new(1).unwrap();
        // A regular file cannot contain an inventory snapshot.
        let unavailable = Store::Files(std::env::current_exe()?);
        let request = |tool: u32, x: u32, y: u32| {
            let mut h = [0u8; 56];
            h[0] = 3;
            for (offset, v) in [(20, tool), (44, x), (48, y)] {
                h[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            h
        };
        let dirt = ItemId::new(2).unwrap();
        state
            .players
            .get_mut(&id)
            .unwrap()
            .inventory
            .try_add(&state.items, dirt, 1)?;
        for h in [
            request(18, x, y),
            request(18, x, y - 1),
            request(18, x + 8, y),
            request(2, x, y - 2),
            request(10, x + 1, y - 1),
            request(18, u32::MAX, y),
        ] {
            let answer = use_tool(
                &unavailable,
                None,
                state,
                account,
                id,
                &h,
                &dialogs::Style::default(),
            )
            .await?;
            assert!(!answer.starts_with(b"KLP3"));
        }
        for h in [request(18, x + 1, y), request(2, x + 1, y - 1)] {
            assert!(use_tool(
                &unavailable,
                None,
                state,
                account,
                id,
                &h,
                &dialogs::Style::default()
            )
            .await
            .is_err());
        }
        assert_eq!(state.players[&id].inventory.count_of(dirt), 1);
        let map = &state.worlds[&world];
        assert_eq!(map.get_tile(x + 1, y).unwrap().fg_raw, 2);
        assert_eq!(map.get_tile(x + 1, y - 1).unwrap().fg_raw, 0);
        assert_eq!(map.get_tile(x, y - 1).unwrap().fg_raw, terrain::EXIT);
        Ok(())
    }
}
