//! Gameplay packets are interpreted only after admission and Shield checks.
use super::missions::Deed;
use super::*;
use crate::permissions::WorldAction;
use crate::{building, logon, protocol::Payload};
use std::collections::BTreeSet;

/// Instead of a player, for what a block or a tree leaves.
const NOBODY: u32 = u32::MAX;
/// Of a tile without much attached to it.
const TILE_SIZE: usize = 117;

fn notice(text: &str) -> Arc<[u8]> {
    logon::console(text).into()
}
fn storage_error() -> ComfortError {
    ComfortError::validation("inventory unavailable")
}

pub(super) fn tile_frame(
    x: u32,
    y: u32,
    cell: TileCell,
    attached: Option<&signs::Attachment>,
) -> Vec<u8> {
    let mut update = vec![0u8; TILE_SIZE];
    update[0] = 4;
    update[4] = 5;
    update[16] = 8;
    update[48..52].copy_from_slice(&x.to_le_bytes());
    update[52..56].copy_from_slice(&y.to_le_bytes());
    update[60..62].copy_from_slice(&(cell.fg_raw as u16).to_le_bytes());
    update[62..64].copy_from_slice(&cell.bg_raw.to_le_bytes());
    let look = decor::drawn(cell.flags);
    update[64..68].copy_from_slice(&look.to_le_bytes());
    if let Some((flag, bytes)) = attached {
        update.resize(TILE_SIZE.max(68 + bytes.len()), 0);
        update[64..68].copy_from_slice(&(flag | look).to_le_bytes());
        update[68..68 + bytes.len()].copy_from_slice(bytes);
    }
    update
}

/// What clients hear, see and animate when a tile changes. The state of the tile alone changes it
/// in silence, so both are sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    Broken,
    /// An item that was put there, and how much fruit a client draws on it.
    Placed(u32, u8),
    /// A ripe tree of this seed was plucked.
    Plucked(u32),
}
pub(super) fn shown_frame(player: PlayerId, (x, y): (u32, u32), what: Shown) -> Vec<u8> {
    let (kind, item, fruit) = match what {
        Shown::Broken => (3, 18, 0),
        Shown::Placed(item, fruit) => (3, item, fruit),
        Shown::Plucked(seed) => (12, seed, 0),
    };
    let mut out = vec![0u8; cracks::FRAME];
    out[0] = 4;
    out[4] = kind;
    out[7] = fruit;
    out[8..12].copy_from_slice(&(player.get() as u32).to_le_bytes());
    if kind == 12 {
        out[12..16].fill(255);
    }
    out[24..28].copy_from_slice(&item.to_le_bytes());
    out[28..32].copy_from_slice(&(x as f32).to_le_bytes());
    out[32..36].copy_from_slice(&(y as f32).to_le_bytes());
    out[48..52].copy_from_slice(&x.to_le_bytes());
    out[52..56].copy_from_slice(&y.to_le_bytes());
    out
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
    /// A packet for everyone in a world.
    Frame {
        world: WorldId,
        frame: Vec<u8>,
    },
    Tile {
        world: WorldId,
        place: (u32, u32),
        frame: Vec<u8>,
        /// For whoever broke something, once it is stored.
        experience: u64,
        /// What it left on the ground.
        seen: Vec<crate::entities::Seen>,
    },
    Purchase {
        credits: i32,
        message: String,
        /// Bought in a dialog, where the box of the store would be in the way.
        quiet: bool,
    },
    Rights(Rights),
    /// Something was dropped or taken.
    Ground {
        world: WorldId,
        seen: Vec<crate::entities::Seen>,
        by: u32,
        /// For whoever did it.
        text: Option<String>,
        /// All gems of whoever took some.
        purse: Option<i32>,
    },
    /// Something that missions count.
    Deed(WorldId, Deed),
    /// Two seeds were mixed into a new tree.
    Splice {
        seed: u32,
        parents: (u32, u32),
    },
    /// The reward of a mission was paid.
    Mission(crate::base::DefId),
    /// The reward of an achievement, by its place in the table.
    Achievement(usize),
    /// The reward for an event was paid.
    Event {
        id: u64,
        gems: u64,
    },
    /// The goods of a letter are stored, so it can be sent.
    Post(Box<super::mail::Post>),
    /// The price of an announcement is set aside, so its time runs.
    Paid,
    /// A guild vault move is stored, so container ID and audit log can be persisted.
    GuildVault(Box<super::ledger::vault::VaultMove>),
    /// Items contributed to a guild cycle are stored, so points can be credited.
    GuildContribution(Box<super::ledger::league::Contributed>),
    /// A settled guild cycle reward was paid in gems.
    GuildClaim {
        cycle: u64,
        gems: u64,
        rank: usize,
        guild_name: String,
        purse: i32,
    },
    /// All gems of a player.
    Purse(i32),
    /// The bag changed without a tile, so it is shown again with this text.
    Bag(String),
    /// Something for everyone in a world to read.
    News {
        world: WorldId,
        text: String,
    },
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
        if !blocks::exists(raw as u32) || inv.count_of(stack.item_id) > 200 {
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
        self.tick = tick;
        if action == 3 && self.active[i] && self.native_logon.is_some() {
            let peer = self.peers[i].ok_or_else(storage_error)?;
            let (account, payload) = self.gate.receive(peer, 0, wire)?;
            if let Payload::Text(_, text) = &payload {
                if !self.native_spawned[i] {
                    if text.lines().any(|l| l == "action|enter_game") {
                        return self.arrive(state, i).await;
                    }
                    // Most come back with enter_game once they have read the item file. Some
                    // never do, and would wait for the menu for ever.
                    if text.lines().any(|l| l == "action|refresh_item_data") {
                        let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                        self.menu_due[i] = tick.saturating_add(hz * 5).max(1);
                    }
                }
                if self.native_spawned[i] && self.writers[i] == Some(account) {
                    let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                    let editor = &mut self.dialogs[i];
                    let now = tick.saturating_mul(1000) / hz;
                    let reply = editor.handle(peer.session()?, text, now)?;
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
                if self.native_spawned[i] && self.writers[i] == Some(account) {
                    if let Some(reply) = self.answer_card(store, state, i, account, text).await {
                        return match self.journeys.take(i) {
                            Some(to) => self.travel(store, state, i, to, tick).await,
                            None => reply,
                        };
                    }
                    if let Some(reply) = self.answer_diary(i, account, text) {
                        return Ok(reply);
                    }
                    if dialogs::field(text, "action") == Some("friends") {
                        let ask = hub::Ask::Show(menus::Place::Portal);
                        let now = ledger::now_ms();
                        let page = self.carry_out(store, state, i, account, ask, now).await;
                        return Ok(self.reply(i, page));
                    }
                    if let Some(reply) = self.window(state, i, account, text).await {
                        return Ok(reply);
                    }
                    if let Some(reply) = self.asks_to_part(state, i, account, text) {
                        return Ok(reply);
                    }
                    if let Some(reply) = self.asks_about(state, i, account, text) {
                        return Ok(reply);
                    }
                    if dialogs::field(text, "action") == Some("setSkin") {
                        if tick >= self.tool_after[i] {
                            let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                            self.tool_after[i] = tick.saturating_add(hz.div_ceil(2));
                            if let Err(e) = self.pick_skin(state, i, account, text) {
                                return Ok(notice(e.message()));
                            }
                        }
                        return Ok(Arc::from([]));
                    }
                    if dialogs::field(text, "action") == Some("wrench") {
                        return Ok(self.wrenched(state, i, text).await);
                    }
                }
                // Checkpoints are handled with movement, because they need its rules.
                if let Some(line) = dialogs::command(text).filter(|l| {
                    self.native_spawned[i]
                        && self.writers[i] == Some(account)
                        && !matches!(*l, "/checkpoint" | "/receipts")
                }) {
                    // Mutes outlive the process, so this is the time of day.
                    let now = ledger::now_ms();
                    let reply = self.typed(store, state, i, account, line, now).await;
                    return match self.journeys.take(i) {
                        Some(to) => self.travel(store, state, i, to, tick).await,
                        None => reply,
                    };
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
                            &self.ledger,
                            &mut self.unconfirmed,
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
                    let Some(id) =
                        destination(text).filter(|id| self.directory.allowed(id, account))
                    else {
                        return Ok(logon::failed_entry().into());
                    };
                    if self.is_full(state, &id, account).await {
                        self.hub.counts.refused_entries += 1;
                        return Ok(logon::failed_entry().into());
                    }
                    let owner = (!Directory::public(&id)).then_some(account);
                    if !self.ledger.knows(&id).await {
                        return Ok(self.await_world(state, i, id, owner, wire).await);
                    }
                    self.ledger.enter(state, &id, owner).await?;
                    let now = ledger::now_ms();
                    let plants = self.ledger.plants(&id).await.into_iter();
                    let mut attachments: Attachments = plants
                        .map(|(place, seed, plant)| (place, self.farm.sprout(seed, plant, now)))
                        .collect();
                    let written = self.ledger.all_words(&id).await.into_iter();
                    attachments.extend(written.map(|(at, words)| {
                        let tile = state.worlds.get(&id).and_then(|w| w.get_tile(at.0, at.1));
                        let raw = tile.map_or(0, |t| t.fg_raw);
                        (at, signs::attachment(raw, &words))
                    }));
                    for (_, lock, tiles) in self.ledger.fences(&id).await {
                        for at in tiles {
                            let there = attachments.remove(&at).unwrap_or_default();
                            attachments.insert(at, locks::cover(there, lock));
                        }
                    }
                    self.directory.entered(id.clone(), account);
                    let Ok(found) = self.ledger.bag(account).await else {
                        return Ok(logon::failed_entry().into());
                    };
                    self.possesses(account, found.0.iter().map(|(raw, _)| u32::from(*raw)));
                    (self.entering, self.shops[i].credits, self.shops[i].history) = found;
                    self.dialogs[i].style = self.styles[i].clone();
                    self.attachments = attachments;
                    self.objects = self.objects_in(&id).await?;
                    self.worn[i] = self.outfit_of(account, &self.entering);
                    self.learn_leash(account).await;
                    self.sky = self.air(&id, now).await;
                    // Whoever is here already hears of a new one from `confirm_edits`.
                    self.skies.retain(|w, _| state.worlds.contains_key(w));
                    self.skies.entry(id.clone()).or_insert(self.sky);
                    let result = self.event(state, action, i, wire, tick);
                    self.entering.clear();
                    self.attachments.clear();
                    if result.is_ok() && self.native_spawned[i] {
                        self.writers[i] = Some(account);
                        self.since[i] = Some(Instant::now());
                    }
                    return result;
                }
                // The player goes through a door.
                Payload::Update { header, extra }
                    if self.native_spawned[i]
                        && header[0] == 7
                        && extra.is_empty()
                        && header[12] & 8 == 0
                        && self.writers[i] == Some(account) =>
                {
                    let word = |n: usize| u32::from_le_bytes(header[n..n + 4].try_into().unwrap());
                    let place = (word(44), word(48));
                    let went = Box::pin(self.through(store, state, i, account, place, tick));
                    if let Some(reply) = went.await {
                        return reply;
                    }
                }
                // The player touches something on the ground.
                Payload::Update { header, .. }
                    if self.native_spawned[i]
                        && header[0] == 11
                        && self.writers[i] == Some(account) =>
                {
                    let n = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);
                    return self.touched(state, i, account, n).await;
                }
                // A double click in the bag.
                Payload::Update { header, .. }
                    if self.native_spawned[i]
                        && header[0] == 10
                        && self.writers[i] == Some(account) =>
                {
                    let raw = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);
                    if tick < self.tool_after[i] || blocks::cloth(raw).is_none() {
                        return Ok(Arc::from([]));
                    }
                    let hz = u64::from(state.config.engine.tick_rate_hz);
                    self.tool_after[i] = tick.saturating_add(hz.div_ceil(6).max(1));
                    return Ok(match self.wear(state, i, raw) {
                        Ok(()) => Arc::from([]),
                        Err(e) => notice(e.message()),
                    });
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
                    // Whatever a player with a line does, it comes out of the water.
                    if self.line_of(i).is_some() {
                        return match self.reel(state, account).await {
                            Err(e) if matches!(e.kind(), ErrorKind::Conflict) => {
                                Ok(logon::overlay(e.message()).into())
                            }
                            done => done.map(|()| Arc::from([])),
                        };
                    }
                    let lucky = self.mood(i).lucky;
                    let result = use_tool(
                        &self.ledger,
                        &mut self.unconfirmed,
                        state,
                        account,
                        id,
                        header,
                        Hand {
                            style: &self.dialogs[i].style,
                            cracks: &mut self.cracks,
                            farm: &mut self.farm,
                            clock: ledger::now_ms(),
                            name: self.native_names[i].as_deref().unwrap_or("Someone"),
                            now: tick.saturating_mul(1000)
                                / u64::from(state.config.engine.tick_rate_hz.max(1)),
                            meals: self.hub.meals.get(&account).copied().unwrap_or_default(),
                            able: abilities::of(&self.worn[i]),
                            lucky,
                        },
                    )
                    .await;
                    // Only the ledger refuses with this kind, before any change.
                    return match result {
                        Err(e)
                            if matches!(
                                e.kind(),
                                ErrorKind::RateLimited | ErrorKind::LimitExceeded
                            ) =>
                        {
                            Ok(notice(e.message()))
                        }
                        Err(e) if e.kind() == ErrorKind::Forbidden => {
                            self.hub.counts.denied_edits += 1;
                            let world = self
                                .here(state, i)
                                .map(|(_, world)| world.to_string())
                                .unwrap_or_default();
                            let _ = self.hub.guard.flag(
                                account,
                                crate::security::Rule::TileRights,
                                world,
                                ledger::now_ms(),
                            );
                            self.hub.guard.watch(account, ledger::now_ms());
                            // An area says whose it is.
                            let area = e.message().starts_with("That area");
                            let world = "You may not do this in this world.";
                            Ok(notice(if area { e.message() } else { world }))
                        }
                        Ok(Used::Damaged(world, frame, told)) => {
                            self.show(state, &world, &frame);
                            if let Some(text) = told {
                                self.hub.push(1 << i, logon::overlay(&text));
                            }
                            Ok(Arc::from([]))
                        }
                        Ok(Used::Unreached) => {
                            let world = self
                                .here(state, i)
                                .map(|(_, world)| world.to_string())
                                .unwrap_or_default();
                            let _ = self.hub.guard.flag(
                                account,
                                crate::security::Rule::Reach,
                                world,
                                ledger::now_ms(),
                            );
                            self.hub.guard.watch(account, ledger::now_ms());
                            Ok(notice("Out of reach."))
                        }
                        Ok(Used::Answered(reply)) => Ok(reply),
                        Ok(
                            used @ (Used::Opens(_)
                            | Used::Stores(..)
                            | Used::Cooks(..)
                            | Used::Sews(..)
                            | Used::Synthesizes(..)
                            | Used::Fuels(_)
                            | Used::Forges(_)
                            | Used::Tends(..)
                            | Used::Eats(_)
                            | Used::Changes(_)
                            | Used::Consumes(..)
                            | Used::Touches(..)
                            | Used::Dyes(..)
                            | Used::Casts(..)
                            | Used::Cages(..)),
                        ) => {
                            let owned = match used {
                                Used::Cooks(..) => "That oven isn't yours!",
                                Used::Sews(..) => "That sewing machine isn't yours!",
                                Used::Fuels(_) | Used::Forges(_) => "That Forge isn't yours!",
                                Used::Tends(..) => "That silkworm isn't yours!",
                                Used::Synthesizes(..) => "That Chemsynth Processor isn't yours!",
                                Used::Touches(..) => "You may not do this in this world.",
                                _ => "This storage belongs to the owner of the world.",
                            };
                            let done = match used {
                                Used::Opens(place) => {
                                    self.open_locker(i, account, place, String::new(), 0).await
                                }
                                Used::Stores(place, raw) => {
                                    self.ask_to_store(state, i, account, place, raw).await
                                }
                                Used::Cooks(place, act) => {
                                    self.cook(state, i, account, place, act).await
                                }
                                Used::Sews(place, act) => {
                                    self.sew(state, i, account, place, act).await
                                }
                                Used::Fuels(place) => {
                                    let act = forging::Act::Fuel;
                                    self.forge(state, i, account, place, act).await
                                }
                                Used::Tends(place, act) => {
                                    self.tend(state, i, account, place, act).await
                                }
                                Used::Forges(place) => self.show_forge(i, account, place).await,
                                Used::Synthesizes(place, act) => {
                                    self.synthesize(state, i, account, place, act).await
                                }
                                Used::Eats(raw) => self.eat(state, account, raw).await,
                                Used::Changes(raw) => {
                                    self.change_lock(state, i, account, raw).await
                                }
                                Used::Consumes(raw, place) => {
                                    self.consume(state, i, account, raw, place).await
                                }
                                Used::Casts(bait, place) => {
                                    self.cast(state, i, account, bait, place).await
                                }
                                Used::Cages(place, raw) => {
                                    self.use_on_cage(i, account, place, raw).await
                                }
                                Used::Dyes(dye, place) => {
                                    self.dye(state, i, account, dye, place).await
                                }
                                Used::Touches(tool, place) => {
                                    self.decorate(state, i, account, tool, place).await
                                }
                                _ => Ok(()),
                            };
                            match done {
                                Ok(()) => Ok(Arc::from([])),
                                Err(e) if e.kind() == ErrorKind::Forbidden => {
                                    let text = owned;
                                    Ok(logon::overlay(text).into())
                                }
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        ErrorKind::Storage | ErrorKind::Internal
                                    ) =>
                                {
                                    Err(e)
                                }
                                Err(e) => Ok(logon::overlay(e.message()).into()),
                            }
                        }
                        Ok(Used::Reads(sign, words, manages)) => {
                            match words {
                                signs::Words::Board(board) => {
                                    self.show_board(i, account, sign, board, manages)
                                }
                                signs::Words::Lock(area) => {
                                    let shown = (area, manages);
                                    self.show_lock(state, i, account, sign, shown)
                                }
                                signs::Words::Sewing(sewing) => {
                                    self.show_sewing(i, sign, &sewing, 0)
                                }
                                signs::Words::Worm(worm) => self.show_worm(i, sign, &worm, manages),
                                signs::Words::Cage(cage) => {
                                    self.show_cage(i, account, sign, &cage, manages)
                                }
                                signs::Words::Trainer(trainer) => {
                                    let shown =
                                        self.show_trainer(state, i, account, sign, &trainer);
                                    return match shown.await {
                                        Err(e) if e.kind() == ErrorKind::Conflict => {
                                            Ok(logon::overlay(e.message()).into())
                                        }
                                        shown => shown.map(|()| Arc::from([])),
                                    };
                                }
                                signs::Words::Oven(oven) => self.show_oven(i, sign, &oven),
                                signs::Words::Dice(dice) => self.show_dice(i, sign, &dice, manages),
                                signs::Words::Case(case) => self.show_case(i, sign, case, manages),
                                signs::Words::Vend(vend) => {
                                    self.show_vend(state, i, sign, vend, manages)
                                }
                                words => self.ask_to_write(i, sign, &words),
                            }
                            Ok(Arc::from([]))
                        }
                        Ok(Used::Mixes(place)) => {
                            self.show_mixer(i, place, 0);
                            Ok(Arc::from([]))
                        }
                        Ok(Used::Tanks(place)) => {
                            self.show_synth(i, place).await;
                            Ok(Arc::from([]))
                        }
                        Ok(Used::Fills(place, raw)) => {
                            self.ask_to_fill(state, i, place, raw);
                            Ok(Arc::from([]))
                        }
                        Ok(used @ (Used::Puts(..) | Used::Undresses(..))) => {
                            let done = match used {
                                Used::Puts(place, raw) => {
                                    self.use_on_case(state, i, account, place, raw).await
                                }
                                Used::Undresses(place, case) => {
                                    self.undress_one(state, i, account, place, case).await
                                }
                                _ => Ok(()),
                            };
                            match done {
                                Ok(()) => Ok(Arc::from([])),
                                Err(e) if e.kind() == ErrorKind::Forbidden => {
                                    Ok(logon::overlay("Only the owner can place items in it.")
                                        .into())
                                }
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        ErrorKind::Storage | ErrorKind::Internal
                                    ) =>
                                {
                                    Err(e)
                                }
                                Err(e) => Ok(logon::overlay(e.message()).into()),
                            }
                        }
                        Err(e) => Err(e),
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
        if self.unconfirmed.is_empty() && !self.hub.feats.wait() {
            return;
        }
        let ledger = &self.ledger;
        let (decided, lost) = ledger.progress().await;
        let uncertain = !lost.is_empty() && ledger.is_uncertain().await;
        let (edits, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.unconfirmed)
            .into_iter()
            .partition(|e| e.ticket < decided);
        let pending: BTreeSet<_> = waiting.iter().map(|e| e.account).collect();
        self.unconfirmed = waiting;
        let (mut shown, mut answers) = (Vec::new(), Vec::new());
        let (mut gained, mut deeds) = (Vec::new(), Vec::new());
        let mut splices = Vec::new();
        let (mut paid, mut posts) = (Vec::new(), Vec::new());
        let mut event_prizes = Vec::new();
        let mut feats = Vec::new();
        let mut guild_vaults = Vec::new();
        let mut guild_contribs = Vec::new();
        let mut guild_claims = Vec::new();
        let mut touched = BTreeSet::new();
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
                    experience,
                    seen,
                } => {
                    let mut left = Vec::new();
                    if kept {
                        let packets = seen
                            .iter()
                            .filter_map(|s| self.grounds.announce(&world, s, NOBODY));
                        left.extend(packets.map(|p| (world.clone(), p.to_vec())));
                        gained.push((account, experience));
                        stored.insert(account);
                    } else {
                        let cell = ledger.tile(&world, place).await;
                        if let (Some(cell), Some(map)) = (cell, state.worlds.get_mut(&world)) {
                            let _ = map.set_tile(place.0, place.1, cell);
                            // Someone may have entered in between and seen it.
                            let now = ledger::now_ms();
                            let there =
                                attached(ledger, &self.farm, &world, cell.fg_raw, place, now).await;
                            frame = tile_frame(place.0, place.1, cell, there.as_ref());
                        }
                    }
                    if let Some(lock) = ledger.fence(&world, place).await {
                        locks::cover_frame(&mut frame, lock);
                    }
                    touched.insert(world.clone());
                    shown.push((world, frame));
                    shown.extend(left);
                }
                Change::Ground {
                    world,
                    seen,
                    by,
                    text,
                    purse,
                } => {
                    if kept {
                        let packets = seen
                            .iter()
                            .filter_map(|s| self.grounds.announce(&world, s, by));
                        let packets: Vec<_> = packets.map(|p| p.to_vec()).collect();
                        shown.extend(packets.into_iter().map(|p| (world.clone(), p)));
                        stored.insert(account);
                        answers.extend(text.map(|t| (account, Change::Answer(t))));
                        answers.extend(purse.map(|n| (account, Change::Purse(n))));
                    }
                }
                Change::Deed(world, deed) => {
                    if kept {
                        deeds.push((account, world, deed));
                    }
                }
                Change::Splice { seed, parents } => {
                    if kept {
                        splices.push((account, seed, parents));
                    }
                }
                Change::Post(post) => {
                    if kept {
                        posts.push((account, *post));
                    }
                }
                Change::Paid => self.hub.announce.paid(account, kept, ledger::now_ms()),
                Change::GuildVault(moved) => {
                    if kept {
                        stored.insert(account);
                        guild_vaults.push(*moved);
                    }
                }
                Change::GuildContribution(contrib) => {
                    if kept {
                        stored.insert(account);
                        guild_contribs.push(*contrib);
                    }
                }
                Change::GuildClaim {
                    cycle,
                    gems,
                    rank,
                    guild_name,
                    purse,
                } => {
                    guild_claims.push((account, cycle, gems, rank, guild_name, purse, kept));
                }
                Change::Mission(id) => {
                    paid.push((account, id, kept));
                }
                Change::Achievement(n) => feats.push((account, n, kept)),
                Change::Event { id, gems } => event_prizes.push((account, id, gems, kept)),
                Change::Frame { world, frame } => {
                    if kept {
                        shown.push((world, frame));
                    }
                }
                Change::News { world, text } => {
                    if kept {
                        shown.push((world, logon::console(&text)));
                    }
                }
                Change::Bag(text) if kept => {
                    stored.insert(account);
                    if !text.is_empty() {
                        answers.push((account, Change::Answer(text)));
                    }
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
                Change::Rights(_) | Change::Answer(_) | Change::Bag(_) | Change::Purse(_) => {}
            }
            if !kept {
                failed.insert(account);
            }
        }
        for (world, frame) in &shown {
            self.show(state, world, frame);
        }
        for world in touched {
            self.show_sky(state, &world, ledger::now_ms()).await;
        }
        for (account, experience) in gained.into_iter().filter(|(_, n)| *n > 0) {
            self.learn(state, account, experience);
        }
        for (account, post) in posts {
            self.posted(account, post, ledger::now_ms());
        }
        for moved in guild_vaults {
            self.finish_guild_vault(moved);
        }
        for contrib in guild_contribs {
            self.finish_guild_contribution(contrib, ledger::now_ms());
        }
        for (account, cycle, gems, rank, guild_name, purse, kept) in guild_claims {
            self.finish_guild_claim(account, cycle, gems, rank, guild_name, purse, kept);
        }
        for (account, id, gems, kept) in event_prizes {
            self.finish_event(account, id, gems, kept);
        }
        for (account, id, kept) in paid {
            self.rewarded(account, id, kept, ledger::now_ms());
        }
        for (account, world, deed) in deeds {
            self.did(account, &world, deed, ledger::now_ms());
        }
        for (account, seed, parents) in splices {
            self.spliced(account, seed, parents);
        }
        for (account, n, kept) in feats {
            self.rewarded_feat(account, n, kept);
        }
        self.pay_achievements().await;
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
                .map(|p| &p.inventory);
            if let Some(bag) = bag {
                let held = bag.slots().iter().flatten();
                self.possesses(*account, held.map(|s| s.item_id.get() as u32));
            }
            let bag = bag.and_then(|bag| logon::inventory_frame(bag).ok());
            if let (Some(i), Some(frame)) = (slot, bag) {
                self.hub.push(1 << i, frame);
            }
        }
        for (account, change) in answers {
            match change {
                Change::Tile { .. }
                | Change::Frame { .. }
                | Change::Ground { .. }
                | Change::News { .. }
                | Change::Deed(..)
                | Change::Splice { .. }
                | Change::Mission(_)
                | Change::Achievement(_)
                | Change::Event { .. }
                | Change::Post(_)
                | Change::Paid
                | Change::GuildVault(_)
                | Change::GuildContribution(_)
                | Change::GuildClaim { .. }
                | Change::Bag(_) => {}
                Change::Purchase {
                    credits,
                    message,
                    quiet,
                } => {
                    if let Some(i) = self.slot_of(account) {
                        self.hub.push(1 << i, logon::credits(credits));
                        let packet = match quiet {
                            true => logon::console(&message),
                            false => logon::purchase_result(&message),
                        };
                        self.hub.push(1 << i, packet);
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
                Change::Purse(gems) => {
                    if let Some(i) = self.slot_of(account) {
                        self.hub.push(1 << i, logon::credits(gems));
                    }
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
    pub(super) async fn is_full(
        &self,
        state: &EngineState,
        id: &WorldId,
        account: AccountId,
    ) -> bool {
        let Some(land) = self.ledger.land(id).await else {
            return false;
        };
        let inside = state.players.values().filter(|p| p.world_id == *id).count();
        land.access.owner().is_some()
            && land.access.owner() != Some(account)
            && (inside >= usize::from(land.settings.max_players)
                || land.access.level(account) == crate::permissions::Access::None)
    }
}

/// What clients have to know about a tree or a sign that is stored in a tile.
pub(super) async fn attached(
    ledger: &ledger::Ledger,
    farm: &farm::Farm,
    world: &WorldId,
    raw: u32,
    place: (u32, u32),
    now: u64,
) -> Option<signs::Attachment> {
    if let Some((seed, plant)) = ledger.plant(world, place).await {
        return Some(farm.sprout(seed, plant, now));
    }
    let words = ledger.words(world, place).await;
    words.map(|words| signs::attachment(raw, &words))
}

/// What a tool needs besides the player and the world.
pub(super) struct Hand<'a> {
    pub style: &'a dialogs::Style,
    pub cracks: &'a mut cracks::Cracks,
    pub farm: &'a mut farm::Farm,
    /// Of the player.
    pub name: &'a str,
    /// Time of day in milliseconds, by which trees grow.
    pub clock: u64,
    /// Milliseconds of the simulation.
    pub now: u64,
    /// What the player ate.
    pub meals: kitchen::Meals,
    /// What the clothes of the player do.
    pub able: abilities::Abilities,
    /// Whether a clover or the like still helps.
    pub lucky: bool,
}

pub(super) enum Used {
    Answered(Arc<[u8]>),
    /// The wrench on a sign by somebody who may write on it, or on a board by anyone. The
    /// last part tells whether they may change objects.
    Reads(signs::Sign, signs::Words, bool),
    /// An item on a block that holds goods.
    Puts((signs::Sign, cases::Form), u32),
    /// An item on a vending machine by somebody who may fill it.
    Fills(signs::Sign, u32),
    /// The wrench on a storage box, and an item on one.
    Opens(signs::Sign),
    Stores(signs::Sign, u32),
    /// An ingredient on an oven, or a punch on one that is in use.
    Cooks(signs::Sign, kitchen::Act),
    /// Cloth on a sewing machine, or a punch on one that is in use.
    Sews(signs::Sign, sewing::Act),
    /// The wrench on a machine that mixes, and on a processor or a tank.
    Mixes(signs::Sign),
    Tanks(signs::Sign),
    /// A tool on a tank.
    Synthesizes(signs::Sign, synth::Act),
    /// Fuel on a forge.
    Fuels(signs::Sign),
    /// The wrench on a forge or an anvil, and a material on an anvil.
    Forges(signs::Sign),
    /// Food and the like on a silkworm, or a punch on one that has thread.
    Tends(signs::Sign, worms::Act),
    Eats(u32),
    /// World Locks for a Diamond Lock, or back.
    Changes(u32),
    /// Something for whoever stands at the tile.
    Consumes(u32, (u32, u32)),
    /// A tool on a tile that stays what it is.
    Touches(u16, (u32, u32)),
    /// A dye for whoever stands at the tile.
    Dyes(u16, (u32, u32)),
    /// A power for the pet in a cage.
    Cages(signs::Sign, u16),
    /// A bait for the water of the tile.
    Casts(u16, (u32, u32)),
    /// A punch on a mannequin that wears something.
    Undresses(signs::Sign, cases::Case),
    /// The tile was too far from where the player stands.
    Unreached,
    /// Everyone in the world sees another crack, and whoever punched may read something.
    Damaged(WorldId, [u8; cracks::FRAME], Option<String>),
}
impl From<Arc<[u8]>> for Used {
    fn from(reply: Arc<[u8]>) -> Self {
        Self::Answered(reply)
    }
}

pub(super) async fn use_tool(
    ledger: &ledger::Ledger,
    unconfirmed: &mut Vec<Unconfirmed>,
    state: &mut EngineState,
    account: AccountId,
    id: PlayerId,
    h: &[u8],
    hand: Hand<'_>,
) -> ComfortResult<Used> {
    let word = |n: usize| u32::from_le_bytes(h[n..n + 4].try_into().unwrap());
    let (tool, x, y) = (word(20), word(44), word(48));
    let actor = state.players.get(&id).ok_or_else(storage_error)?;
    let world = state
        .worlds
        .get(&actor.world_id)
        .ok_or_else(storage_error)?;
    let Some(tile) = world.get_tile(x, y) else {
        return Ok(Used::Answered(Arc::from([])));
    };
    let further = if tool == 18 { hand.able.far } else { 0 };
    if !building::reaches(actor.body, x, y, further) {
        return Ok(Used::Unreached);
    }
    let Some(item) = ItemId::new(tool.into()) else {
        return Ok(Used::Answered(Arc::from([])));
    };
    if actor.inventory.count_of(item) == 0 {
        return Ok(notice("Item unavailable.").into());
    }
    let place = (x, y);
    let front = tile.fg_raw;
    let provides = hand.farm.provides(front);
    let tree = match provides || hand.farm.is_seed(front) {
        true => ledger.plant(&actor.world_id, place).await.map(|p| p.1),
        false => None,
    };
    let ripens = tree.map(|t| hand.farm.left(front, t, hand.clock));
    if tool != 18 && blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Locker) {
        let there = signs::Sign {
            world: actor.world_id.clone(),
            place,
            raw: front,
        };
        return Ok(match tool {
            32 => Used::Opens(there),
            _ => Used::Stores(there, tool),
        });
    }
    let fuel = tool == u32::from(forging::FUEL);
    if tool == 32 || fuel || synth::is_tool(tool) || forging::is_material(tool) {
        let there = || signs::Sign {
            world: actor.world_id.clone(),
            place,
            raw: front,
        };
        match (blocks::find(front).map(|b| b.kind), tool) {
            (Some(blocks::Kind::Mixer), 32) => return Ok(Used::Mixes(there())),
            (Some(blocks::Kind::Synth | blocks::Kind::Tank), 32) => {
                return Ok(Used::Tanks(there()))
            }
            (Some(blocks::Kind::Forge | blocks::Kind::Anvil), 32) => {
                return Ok(Used::Forges(there()))
            }
            (Some(blocks::Kind::Forge), _) if fuel => return Ok(Used::Fuels(there())),
            (Some(blocks::Kind::Anvil), raw) if forging::is_material(raw) => {
                return Ok(Used::Forges(there()))
            }
            (Some(blocks::Kind::Tank), tool) if synth::is_tool(tool) => {
                let act = synth::Act::Use(tool as u16);
                return Ok(Used::Synthesizes(there(), act));
            }
            _ => {}
        }
    }
    let locked = blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Lock);
    let mut lock = None;
    if locked && matches!(tool, 18 | 32) {
        if let Some(signs::Words::Lock(area)) = ledger.words(&actor.world_id, place).await {
            let action = WorldAction::Break;
            let may = ledger.may(account, &actor.world_id, action, place).await;
            let member = tool == 32 && area.members.contains_key(&account);
            if may.is_err() && !member {
                let text = match tool {
                    32 => "I'm unable to pick the lock.".into(),
                    _ => locks::told(front, &area, account),
                };
                return Ok(Used::Answered(logon::overlay(&text).into()));
            }
            lock = Some((area, may.is_ok()));
        }
    }
    if tool == 32 {
        if let Some((area, manages)) = lock {
            let sign = signs::Sign {
                world: actor.world_id.clone(),
                place,
                raw: front,
            };
            return Ok(Used::Reads(sign, signs::Words::Lock(area), manages));
        }
        let words = ledger.words(&actor.world_id, place).await;
        let state = match (&words, blocks::find(front).map(|b| b.kind)) {
            (Some(signs::Words::Switch(on)), Some(blocks::Kind::Gate)) => {
                [". It is closed", ". It is open"][usize::from(*on)]
            }
            (Some(signs::Words::Sky(sky)), _) => [". It is off", ". It is on"][usize::from(sky.on)],
            (Some(signs::Words::Steam(steam)), _) => steam.told(hand.clock),
            (Some(signs::Words::Switch(on)), _) => [". It is off", ". It is on"][usize::from(*on)],
            _ => "",
        };
        if let Some(words) =
            words.filter(|w| !matches!(w, signs::Words::Switch(_) | signs::Words::Steam(_)))
        {
            let action = WorldAction::ModifyObjects;
            let may = match words {
                // Builders may not take what others put there.
                signs::Words::Case(_) | signs::Words::Vend(_) | signs::Words::Cage(_) => {
                    let action = WorldAction::ManageSettings;
                    ledger.may(account, &actor.world_id, action, place).await
                }
                _ => ledger.may(account, &actor.world_id, action, place).await,
            };
            let public = matches!(
                words,
                signs::Words::Board(_)
                    | signs::Words::Dice(_)
                    | signs::Words::Case(_)
                    | signs::Words::Vend(_)
                    | signs::Words::Oven(_)
                    | signs::Words::Sewing(_)
                    | signs::Words::Worm(_)
                    | signs::Words::Cage(_)
                    | signs::Words::Trainer(_)
            );
            if may.is_ok() || public {
                let sign = signs::Sign {
                    world: actor.world_id.clone(),
                    place,
                    raw: front,
                };
                return Ok(Used::Reads(sign, words, may.is_ok()));
            }
        }
        let label = blocks::name(front).unwrap_or("Block".into());
        let behind = match tile.bg_raw {
            0 => "nothing".into(),
            raw => blocks::name(raw.into()).unwrap_or("another block".into()),
        };
        let growth = match ripens {
            Some(0) if provides => ". Punch it to collect".into(),
            Some(s) if provides => format!(
                ". Ready in {}",
                crate::text::format::duration(u64::from(s) * 1000)
            ),
            Some(0) => ". The tree is ripe".into(),
            Some(s) => format!(
                ". Ripe in {}",
                crate::text::format::duration(u64::from(s) * 1000)
            ),
            None => String::new(),
        };
        let mixed = match tree {
            Some(t) if !provides => match t.splice {
                Some((a, b, _)) => format!(
                    ". Spliced from {} and {}",
                    blocks::name(a).unwrap_or("a seed".into()),
                    blocks::name(b).unwrap_or("a seed".into())
                ),
                None if t.spliced => ". Spliced".into(),
                None => String::new(),
            },
            _ => String::new(),
        };
        let text = format!("{label} ({x}, {y}), behind it {behind}{mixed}{growth}{state}");
        return Ok(hand.style.panel("Block inspector", &text, 32).into());
    }
    if let Some(blocks::Kind::Case(form)) = blocks::find(front).map(|b| b.kind) {
        let there = signs::Sign {
            world: actor.world_id.clone(),
            place,
            raw: front,
        };
        let dresses = form == cases::Form::Mannequin;
        // Walls go behind a mannequin like behind anything else.
        if tool != 18 && (!dresses || blocks::cloth(tool).is_some()) {
            return Ok(Used::Puts((there, form), tool));
        }
        let words = match tool {
            18 => ledger.words(&actor.world_id, place).await,
            _ => None,
        };
        if let Some(signs::Words::Case(case)) = words {
            if !case.things.is_empty() {
                let action = WorldAction::ManageSettings;
                let may = ledger.may(account, &actor.world_id, action, place).await;
                if dresses && may.is_ok() {
                    return Ok(Used::Undresses(there, case));
                }
                let name = blocks::name(front).unwrap_or("block".into());
                let text = format!("Empty the {name} before breaking it!");
                return Ok(Used::Answered(logon::overlay(&text).into()));
            }
        }
    }
    if blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Vending) {
        if tool != 18 {
            let action = WorldAction::ManageSettings;
            let may = ledger.may(account, &actor.world_id, action, place).await;
            if may.is_err() {
                let text = "Only the owner can place items in it.";
                return Ok(Used::Answered(logon::overlay(text).into()));
            }
            let there = signs::Sign {
                world: actor.world_id.clone(),
                place,
                raw: front,
            };
            return Ok(Used::Fills(there, tool));
        }
        let words = ledger.words(&actor.world_id, place).await;
        if matches!(words, Some(signs::Words::Vend(v)) if v.stock > 0 || v.kept > 0) {
            let name = blocks::name(front).unwrap_or("machine".into());
            let text = format!("Empty the {name} before breaking it!");
            return Ok(Used::Answered(logon::overlay(&text).into()));
        }
    }
    if tool == 18 && blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Locker) {
        let words = ledger.words(&actor.world_id, place).await;
        if matches!(words, Some(signs::Words::Locker(l)) if l.full) {
            let name = blocks::name(front).unwrap_or("box".into());
            let text = format!("Empty the {name} before breaking it!");
            return Ok(Used::Answered(logon::overlay(&text).into()));
        }
    }
    if blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Cage) {
        let words = ledger.words(&actor.world_id, place).await;
        if matches!(&words, Some(signs::Words::Cage(c)) if tool == 18 && !c.powers.is_empty()) {
            let text = "There is a pet in it! Put it on your leash or set it free first.";
            return Ok(Used::Answered(logon::overlay(text).into()));
        }
        if pets::is_for_cage(tool) {
            let there = signs::Sign {
                world: actor.world_id.clone(),
                place,
                raw: front,
            };
            return Ok(Used::Cages(there, tool as u16));
        }
    }
    if blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Oven) {
        let words = ledger.words(&actor.world_id, place).await;
        let busy = matches!(words, Some(signs::Words::Oven(o)) if !o.food.is_empty());
        let act = match tool {
            18 => busy.then_some(kitchen::Act::Serve),
            raw => {
                let raw = u16::try_from(raw).ok();
                let food = raw.filter(|r| kitchen::cookable((*r).into()));
                food.map(|raw| kitchen::Act::Add(raw, None))
            }
        };
        if let Some(act) = act {
            let there = signs::Sign {
                world: actor.world_id.clone(),
                place,
                raw: front,
            };
            return Ok(Used::Cooks(there, act));
        }
    }
    if blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Sewing) {
        let words = ledger.words(&actor.world_id, place).await;
        let busy = matches!(words, Some(signs::Words::Sewing(s)) if !s.0.is_empty());
        let act = match tool {
            18 => busy.then_some(sewing::Act::Undo),
            raw if sewing::sewable(raw) => match sewing::spun(raw as u16) {
                Some(_) => Some(sewing::Act::Spin(raw as u16)),
                None => Some(sewing::Act::Add(raw as u16, None)),
            },
            _ => None,
        };
        if let Some(act) = act {
            let there = signs::Sign {
                world: actor.world_id.clone(),
                place,
                raw: front,
            };
            return Ok(Used::Sews(there, act));
        }
    }
    let mut worm = None;
    if blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Worm) {
        if let Some(signs::Words::Worm(found)) = ledger.words(&actor.world_id, place).await {
            let act = match tool {
                18 if found.ready(hand.clock) => Some(worms::Act::Harvest),
                raw if worms::is_care(raw) => Some(worms::Act::Use(raw as u16)),
                _ => None,
            };
            if let Some(act) = act {
                let there = signs::Sign {
                    world: actor.world_id.clone(),
                    place,
                    raw: front,
                };
                return Ok(Used::Tends(there, act));
            }
            worm = Some(found);
        }
    }
    // A leash or a saddle takes the worm away, and leaves one to wear.
    let caught = match &worm {
        Some(worm) if worms::catches(tool) => match worm.caught(tool, hand.clock) {
            Ok(pet) => Some(pet),
            Err(e) => return Ok(Used::Answered(logon::overlay(e.message()).into())),
        },
        _ => None,
    };
    if wealth::is_lock(tool) {
        // On oneself, as in the original. Worlds are not locked with them yet.
        if building::overlaps(actor.body, place.0, place.1) {
            return Ok(Used::Changes(tool));
        }
        let text = "Tap yourself to change World Locks into Diamond Locks, or back.";
        return Ok(Used::Answered(logon::overlay(text).into()));
    }
    if kitchen::edible(tool) {
        return Ok(Used::Eats(tool));
    }
    if fishing::is_bait(tool) {
        return Ok(Used::Casts(tool as u16, place));
    }
    if colors::is_dye(tool) {
        return Ok(Used::Dyes(tool as u16, place));
    }
    if decor::is_tool(tool) {
        return Ok(Used::Touches(tool as u16, place));
    }
    if effects::usable(tool) {
        return Ok(Used::Consumes(tool, place));
    }
    let more = |raw: u32| blocks::find(raw).filter(|_| ledger.sells_blocks());
    let known = |raw: u32| matches!(raw, 2 | 10) || more(raw).is_some();
    // A whistle is used up and brings a trainer. Nothing is left of one that is sent away.
    let whistles = tool == u32::from(pets::WHISTLE.0);
    let builds = if whistles { pets::TRAINER.into() } else { tool };
    let trainer = blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Trainer);
    let sowing = hand.farm.is_seed(tool);
    // The block in front goes first, then the wall behind it.
    let target = match front {
        0 => tile.bg_raw.into(),
        front => front,
    };
    let breaks = caught.is_some()
        || tool == 18
            && match front {
                0 => more(target).is_some(),
                _ => known(front) || tree.is_some(),
            };
    let strong = || {
        let bubble = logon::bubble(id.get() as i32, "It's too strong to break.");
        let sound = logon::sound(id.get() as i32, sounds::TOO_STRONG);
        let both = logon::ordered_packets(&[&bubble, &sound]);
        Ok(Used::Answered(both.into()))
    };
    if !breaks && !known(builds) && !sowing {
        return match (tool, target) {
            // A punch into the air is no mistake.
            (18, 0) => Ok(Used::Answered(Arc::from([]))),
            (18, _) => strong(),
            _ => Ok(notice("Cannot edit this tile.").into()),
        };
    }
    if tile.flags.0 & TileFlags::PROTECTED.0 != 0 {
        return match tool {
            18 => strong(),
            _ => Ok(notice("Protected tile.").into()),
        };
    }
    if breaks && blocks::find(front).is_some_and(|b| b.kind == blocks::Kind::Dice) {
        let throw = dice::Throw {
            by: account,
            name: hand.name.into(),
            face: hand.farm.below(dice::Dice::faces(front)) as u8,
            at: hand.clock,
        };
        let there = signs::Sign {
            world: actor.world_id.clone(),
            place,
            raw: front,
        };
        // A punch that throws does no damage. Those in between do, for whoever may break it.
        match dice::throw(ledger, unconfirmed, there, throw, id).await {
            Ok(()) => return Ok(Used::Answered(Arc::from([]))),
            Err(e) if e.kind() == ErrorKind::Conflict => {
                let action = WorldAction::Break;
                let may = ledger.may(account, &actor.world_id, action, place).await;
                if may.is_err() {
                    return Ok(Used::Answered(logon::overlay(e.message()).into()));
                }
            }
            Err(e) => return Err(e),
        }
    }
    let natural = breaks && tree.is_none() && tile.flags.contains(decor::NATURAL);
    let experience = match (breaks, tree) {
        (false, _) => 0,
        _ if natural => 1,
        (true, None) => hand.farm.experience(target),
        (true, Some(_)) if provides => hand.farm.experience(front),
        (true, Some(_)) if ripens == Some(0) => hand.farm.experience(front - 1),
        (true, Some(_)) => 0,
    };
    let fed = |boost| hand.meals.has(boost, hand.clock);
    let experience = match fed(kitchen::Boost::Experience) {
        true => experience + experience.div_ceil(2),
        false => experience,
    };
    let mut extra = ledger::Extra::default();
    let replacement = if breaks {
        let action = WorldAction::Break;
        ledger.may(account, &actor.world_id, action, place).await?;
        // Ripe trees and providers are plucked with a single punch.
        let whole = ripens != Some(0) && caught.is_none();
        let hit = (target, hand.able.damage);
        if whole && !hand.cracks.strike(&actor.world_id, place, hit, hand.now) {
            let frame = cracks::frame(id, place, hand.able.damage);
            let here = actor.world_id.clone();
            let mut told = None;
            if front == target {
                if let Some(signs::Words::Board(board)) = ledger.words(&here, place).await {
                    told = board.count(&blocks::name(front).unwrap_or("Mailbox".into()));
                }
                let weather = blocks::weather(front).is_some() || sky::form(front).is_some();
                let rests = weather && !hand.cracks.turns(&here, place, hand.now);
                if !rests {
                    flip(ledger, unconfirmed, state, account, &here, place).await?;
                }
            }
            return Ok(Used::Damaged(here, frame, told));
        }
        let ready = provides && ripens == Some(0);
        let mut goods = match tree {
            Some(plant) if ready => hand.farm.provided(front, plant, hand.clock),
            Some(_) if provides => hand.farm.broken(front),
            Some(plant) if ripens == Some(0) => hand.farm.harvested(front, plant),
            Some(_) => hand.farm.uprooted(front),
            None => match (caught, &worm) {
                (Some(pet), _) => vec![(pet.into(), 1)],
                // Or a dead one would be as good as new.
                (_, Some(worm)) if worm.is_dead(hand.clock) => Vec::new(),
                _ if trainer => Vec::new(),
                // Or players would make worlds only to take them apart.
                _ if natural => Vec::new(),
                _ => hand.farm.broken(target),
            },
        };
        // Only for blocks that are lost, or one that always comes back would make gems for ever.
        let lost = !trainer
            && !natural
            && tree.is_none()
            && worm.is_none()
            && goods.iter().all(|g| g.0 != target);
        if lost && fed(kitchen::Boost::Gems) && hand.farm.below(10) == 0 {
            goods.push((crate::entities::GEMS.get() as u32, 1));
        }
        if lost && hand.lucky && hand.farm.below(8) == 0 {
            goods.push((crate::entities::GEMS.get() as u32, 1));
        }
        if let Some(raw) = forging::hidden(target, |n| hand.farm.below(n)).filter(|_| lost) {
            goods.push((raw, 1));
        }
        let ripe = tree.is_some() && !provides && ripens == Some(0);
        if ripe && fed(kitchen::Boost::Harvest) && hand.farm.below(4) == 0 {
            goods[0].1 += 1;
        }
        // A lock goes back into the bag, or strangers could take it.
        extra.leaves = (!locked).then(|| hand.farm.scatter(goods, place));
        extra.spends = caught.map(|_| tool);
        extra.plant = ready.then(|| farm::Farm::tended(hand.clock));
        match ready {
            true => tile,
            false => TileCell {
                bg_raw: if front == 0 { 0 } else { tile.bg_raw },
                flags: decor::water(tile.flags),
                ..TileCell::AIR
            },
        }
    } else if sowing {
        extra = hand
            .farm
            .planted(tool, hand.clock, fed(kitchen::Boost::Growth));
        let says = |text: &str| Used::Answered(logon::bubble(id.get() as i32, text).into());
        let grows = match tree.filter(|_| !provides) {
            None if front == 0 => tool,
            None => return Ok(notice("Something is already here.").into()),
            Some(t) if t.spliced => {
                return Ok(says("Three seeds do not mix. This tree has two already."))
            }
            Some(_) if ripens == Some(0) => {
                return Ok(says("This tree is too big to add another seed."))
            }
            Some(_) => {
                let Some(grows) = hand.farm.spliced(front, tool) else {
                    let name = diary::seed_label;
                    let text = format!("`w{}`` and `w{}`` do not mix.", name(front), name(tool));
                    return Ok(says(&text));
                };
                if let Some(plant) = &mut extra.plant {
                    plant.fruit = hand.farm.drawn(grows);
                    plant.spliced = true;
                    plant.splice = Some((front.min(tool), front.max(tool), account));
                }
                grows
            }
        };
        TileCell {
            fg_raw: grows,
            bg_raw: tile.bg_raw,
            ..TileCell::AIR
        }
    } else {
        extra.spends = whistles.then_some(tool);
        let placed = match blocks::find(builds) {
            Some(block) => block.placed(tile),
            None => (front == 0).then_some(TileCell {
                bg_raw: tile.bg_raw,
                ..TileCell::solid(item)
            }),
        };
        let Some(placed) = placed else {
            return Ok(notice("Something is already here.").into());
        };
        /// The bit of a player who looks to the left.
        const LEFT: u8 = 0x10;
        let placed = match placed.fg_raw != front {
            true => decor::facing(placed, h[12] & LEFT != 0),
            false => placed,
        };
        // Nobody can get stuck in a block that is not solid.
        if placed.is_solid()
            && !tile.is_solid()
            && state
                .players
                .values()
                .any(|p| p.world_id == actor.world_id && building::overlaps(p.body, x, y))
        {
            return Ok(notice("Tile occupied.").into());
        }
        if hand.farm.provides(placed.fg_raw) && placed.fg_raw != front {
            extra.plant = Some(farm::Farm::tended(hand.clock));
        }
        placed
    };
    if replacement.fg_raw != front {
        extra.words = signs::Words::blank(replacement.fg_raw);
        let places = blocks::find(replacement.fg_raw).map(|b| b.kind);
        if places == Some(blocks::Kind::Worm) && worms::is_full(world) {
            let text = "This world has 40 silkworms already.";
            return Ok(Used::Answered(logon::overlay(text).into()));
        }
        if places == Some(blocks::Kind::Lock) {
            let may = ledger.may_lock(account, &actor.world_id, place).await;
            if let Err(e) = may {
                return Ok(Used::Answered(logon::overlay(e.message()).into()));
            }
            let area = locks::blank(replacement.fg_raw, account, hand.name);
            extra.words = Some(signs::Words::Lock(area));
        }
    }
    let mut next = actor.inventory.clone();
    if !breaks || caught.is_some() {
        next.try_remove(item, 1)?;
    } else if locked {
        let back = ItemId::new(front.into()).ok_or_else(storage_error)?;
        if next.try_add(&state.items, back, 1).is_err() {
            let text = "I better not break that, I have no room to pick it up!";
            return Ok(Used::Answered(logon::overlay(text).into()));
        }
    }
    let freed = match (breaks, &lock) {
        (true, Some(_)) => ledger.fences(&actor.world_id).await,
        _ => Vec::new(),
    };
    let freed = freed.into_iter().find(|f| f.0 == place).map(|f| f.2);
    let there = match (&extra.plant, &extra.words) {
        (Some(plant), _) => Some(hand.farm.sprout(replacement.fg_raw, *plant, hand.clock)),
        (_, Some(words)) => Some(signs::attachment(replacement.fg_raw, words)),
        // A wall behind a tree or a sign leaves it as it is.
        _ if replacement.fg_raw == front => {
            attached(ledger, hand.farm, &actor.world_id, front, place, hand.clock).await
        }
        _ => None,
    };
    let update = tile_frame(x, y, replacement, there.as_ref());
    let mut bag = snapshot(&next)?;
    bag.sort_unstable();
    let fruit = extra.plant.filter(|_| sowing).map_or(0, |p| p.fruit);
    let moved = ledger
        .change_later(account, &actor.world_id, place, replacement, &bag, extra)
        .await?;
    hand.cracks.forget(&actor.world_id, (x, y));
    let mut told = Vec::new();
    if let Some(area) = &moved.area {
        let world = actor.world_id.clone();
        let frame = locks::frame(place, replacement.fg_raw, area);
        told.push(Change::Frame { world, frame });
        told.push(Change::Answer("Area locked.".into()));
    }
    if let Some(tiles) = freed {
        told = locks::released(ledger, hand.farm, &actor.world_id, tiles).await;
    }
    unconfirmed.extend(told.into_iter().map(|change| Unconfirmed {
        ticket: moved.ticket,
        account,
        change,
    }));
    let deed = match (breaks, tree) {
        (false, _) if sowing => Some(Deed::Planted(tool)),
        (false, _) => Some(Deed::Placed(builds)),
        (true, Some(_)) if !provides && ripens == Some(0) => Some(Deed::Harvested(front)),
        (true, None) if caught.is_none() => Some(Deed::Broke(target)),
        _ => None,
    };
    unconfirmed.extend(deed.map(|deed| Unconfirmed {
        ticket: moved.ticket,
        account,
        change: Change::Deed(actor.world_id.clone(), deed),
    }));
    if !breaks && sowing && tree.is_some() {
        unconfirmed.push(Unconfirmed {
            ticket: moved.ticket,
            account,
            change: Change::Splice {
                seed: replacement.fg_raw,
                parents: (front, tool),
            },
        });
    }
    let plucked = ripens == Some(0) && tree.is_some() && !provides;
    let what = match breaks {
        true if plucked => Some(Shown::Plucked(front)),
        // A provider stays, and a caught worm is no broken block.
        true if caught.is_some() || (provides && ripens == Some(0)) => None,
        true => Some(Shown::Broken),
        // A mixed tree is another one than the seed that was used.
        false if sowing && tree.is_some() => None,
        false => Some(Shown::Placed(builds, fruit)),
    };
    unconfirmed.extend(what.map(|what| Unconfirmed {
        ticket: moved.ticket,
        account,
        change: Change::Frame {
            world: actor.world_id.clone(),
            frame: shown_frame(id, place, what),
        },
    }));
    // The reply comes from `confirm_edits`, once this is stored.
    unconfirmed.push(Unconfirmed {
        ticket: moved.ticket,
        account,
        change: Change::Tile {
            world: actor.world_id.clone(),
            place: (x, y),
            frame: update,
            experience,
            seen: moved.seen,
        },
    });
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
    Ok(Used::Answered(Arc::from([])))
}

/// Turns the switch or gate in a tile, if there is one. Clients hear of it once it is stored.
async fn flip(
    ledger: &ledger::Ledger,
    unconfirmed: &mut Vec<Unconfirmed>,
    state: &mut EngineState,
    account: AccountId,
    world: &WorldId,
    place: (u32, u32),
) -> ComfortResult<()> {
    let Some(old) = ledger.words(world, place).await else {
        return Ok(());
    };
    let Some(words) = old.turned(ledger::now_ms()) else {
        return Ok(());
    };
    let (x, y) = place;
    let map = state.worlds.get(world).ok_or_else(storage_error)?;
    let raw = map.get_tile(x, y).ok_or_else(storage_error)?.fg_raw;
    let kind = blocks::find(raw).ok_or_else(storage_error)?.kind;
    // Nobody gets stuck in a gate that closes.
    let shuts = matches!(
        kind,
        blocks::Kind::Gate | blocks::Kind::Mixer | blocks::Kind::Steam(steam::Role::Door)
    );
    let closes = shuts && old.is_on();
    let mut inside = state.players.values().filter(|p| p.world_id == *world);
    if closes && inside.any(|p| building::overlaps(p.body, x, y)) {
        return Ok(());
    }
    if closes && kind == blocks::Kind::Mixer {
        let mixed = ledger.mix_later(account, world, (place, raw)).await?;
        let there = signs::attachment(raw, &words);
        let tile = Change::Tile {
            world: world.clone(),
            place,
            frame: tile_frame(x, y, mixed.cell, Some(&there)),
            experience: u64::from(mixed.made.is_ok()),
            seen: mixed.seen,
        };
        let told = mixed.made.map(mixing::told).unwrap_or_else(|why| why);
        let changes = [tile, Change::Answer(told)];
        unconfirmed.extend(changes.map(|change| Unconfirmed {
            ticket: mixed.ticket,
            account,
            change,
        }));
        let map = state.worlds.get_mut(world).ok_or_else(storage_error)?;
        return map.set_tile(x, y, mixed.cell);
    }
    // Turning one machine on stops the others.
    let makes_weather = blocks::weather(raw).is_some() || sky::form(raw).is_some();
    let stopped = match makes_weather && words.is_on() {
        true => sky::others(ledger, world, place).await,
        false => Vec::new(),
    };
    let turned = ledger.write_later(account, world, (place, raw), &words);
    let Some((cell, ticket)) = turned.await? else {
        return Ok(());
    };
    unconfirmed.push(Unconfirmed {
        ticket,
        account,
        change: Change::Tile {
            world: world.clone(),
            place,
            frame: tile_frame(x, y, cell, Some(&signs::attachment(raw, &words))),
            experience: 0,
            seen: Vec::new(),
        },
    });
    unconfirmed.extend(stopped.into_iter().map(|(place, frame)| Unconfirmed {
        ticket,
        account,
        change: Change::Tile {
            world: world.clone(),
            place,
            frame,
            experience: 0,
            seen: Vec::new(),
        },
    }));
    let map = state.worlds.get_mut(world).ok_or_else(storage_error)?;
    map.set_tile(x, y, cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare<'a>(
        style: &'a dialogs::Style,
        cracks: &'a mut cracks::Cracks,
        farm: &'a mut farm::Farm,
    ) -> Hand<'a> {
        let (now, clock) = (0, 0);
        Hand {
            style,
            cracks,
            farm,
            name: "Alpha",
            clock,
            now,
            meals: Default::default(),
            lucky: false,
            able: abilities::of(&Default::default()),
        }
    }

    #[tokio::test]
    async fn rejected_edits_leave_world_and_inventory_unchanged() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        let world = WorldId::parse("TEST42")?;
        ledger.enter(state, &world, None).await?;
        let (x, y) = terrain::safe_position(state, &world, None)?.unwrap();
        let id = terrain::enter(state, 1, &world, (x, y))?;
        player::equip(state, id)?;
        let point = Checkpoint::capture(state, id).unwrap();
        let (x, y) = (point.x, point.floor);
        let account = AccountId::new(1).unwrap();
        let request = |tool: u32, x: u32, y: u32| {
            let mut h = [0u8; 56];
            h[0] = 3;
            for (offset, v) in [(20, tool), (44, x), (48, y)] {
                h[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            h
        };
        let style = dialogs::Style::default();
        let dirt = ItemId::new(2).unwrap();
        let give = |state: &mut EngineState| {
            let items = &state.items;
            let bag = &mut state.players.get_mut(&id).unwrap().inventory;
            bag.try_add(items, dirt, 1)
        };
        let mut unconfirmed = Vec::new();
        let mut cracks = cracks::Cracks::default();
        let mut farm = farm::Farm::new(Default::default());
        give(state)?;
        for h in [
            request(18, x, y),
            request(18, x, y - 1),
            request(18, x + 8, y),
            request(10, x + 1, y - 1),
            request(18, u32::MAX, y),
        ] {
            use_tool(
                &ledger,
                &mut unconfirmed,
                state,
                account,
                id,
                &h,
                bare(&style, &mut cracks, &mut farm),
            )
            .await?;
        }
        // The ledger knows of no dirt, so the engine's copy cannot spend it.
        let h = request(2, x + 1, y - 1);
        let place = use_tool(
            &ledger,
            &mut unconfirmed,
            state,
            account,
            id,
            &h,
            bare(&style, &mut cracks, &mut farm),
        )
        .await;
        assert!(place.is_err() && unconfirmed.is_empty());
        assert_eq!(state.players[&id].inventory.count_of(dirt), 1);
        let map = &state.worlds[&world];
        assert_eq!(map.get_tile(x + 1, y - 1).unwrap().fg_raw, 0);
        assert_eq!(map.get_tile(x, y - 1).unwrap().fg_raw, terrain::EXIT);
        Ok(())
    }
}
