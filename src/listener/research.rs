//! Opt-in research telemetry (Retro telemetry v1). It watches state after each event and
//! never changes gameplay. Account names, account IDs, tickets and packet text are not written.
use super::{Connections, Page, Result, LIMIT};
use comfort::prelude::*;
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    io::{BufWriter, Write as _},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const QUEUE: usize = 8192;
const TICK_REPORT: Duration = Duration::from_secs(10);
/// Items a bag can hold: soil, rock, fist and wrench.
const ITEMS: [u32; 4] = [2, 10, 18, 32];
const CREDITS: &str = "test-credits";
/// A change this long after a request is no longer attributed to it.
const ATTRIBUTED: Duration = Duration::from_secs(2);

/// What a client asked for that can change its bag or balance.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Edit,
    Purchase,
}

#[derive(Default)]
struct Seen {
    session: Option<u64>,
    /// The `connected` event, then the latest request: what a later effect can name as its cause.
    trigger: Option<u64>,
    ready: bool,
    world: Option<WorldId>,
    tile: (u32, u32),
    /// Bag and balance as last reported. None outside of worlds.
    holds: Option<([u32; ITEMS.len()], i32)>,
    asked: Option<(Asked, Option<u64>, Instant)>,
}

pub(super) struct Exporter {
    tx: Option<SyncSender<String>>,
    writer: Option<JoinHandle<std::io::Result<()>>>,
    start: Instant,
    base_ms: u64,
    seq: u64,
    dropped: u64,
    slots: [Seen; LIMIT],
    mapped: BTreeSet<WorldId>,
    ticks: (u64, u64, u64, Instant),
}

fn write_lines(rx: Receiver<String>, file: std::fs::File) -> std::io::Result<()> {
    let mut out = BufWriter::new(file);
    while let Ok(mut line) = rx.recv() {
        loop {
            out.write_all(line.as_bytes())?;
            match rx.try_recv() {
                Ok(next) => line = next,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        out.flush()?;
    }
    out.get_ref().sync_all()
}

impl Exporter {
    /// A configured but unusable directory is an error, never a silent fallback.
    pub(super) fn from_env() -> Result<Option<Self>> {
        let Some(dir) = std::env::var_os("KELP_RETRO_DIR") else {
            return Ok(None);
        };
        let origin = std::env::var("KELP_RETRO_ORIGIN").unwrap_or_else(|_| "simulation".into());
        Self::open(Path::new(&dir), &origin).map(Some)
    }

    pub(super) fn open(dir: &Path, origin: &str) -> Result<Self> {
        if !dir.is_absolute() || !dir.is_dir() {
            return Err("KELP_RETRO_DIR must be an existing absolute directory".into());
        }
        if !matches!(origin, "simulation" | "live") {
            return Err("KELP_RETRO_ORIGIN must be simulation or live".into());
        }
        let base_ms = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
        let session = format!("kelp-{base_ms}-{}", std::process::id());
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join(format!("{session}.ndjson")))?;
        let (tx, rx) = sync_channel(QUEUE);
        tx.try_send(format!(
            "{{\"retro\":\"telemetry\",\"v\":1,\"session\":\"{session}\",\"build\":\"{}\",\"origin\":\"{origin}\"}}\n",
            env!("CARGO_PKG_VERSION")
        ))?;
        let start = Instant::now();
        Ok(Self {
            tx: Some(tx),
            writer: Some(std::thread::spawn(move || write_lines(rx, file))),
            start,
            base_ms,
            seq: 0,
            dropped: 0,
            slots: std::array::from_fn(|_| Seen::default()),
            mapped: BTreeSet::new(),
            ticks: (0, 0, 0, start),
        })
    }

    /// Never blocks the game loop. A dropped event still uses up its sequence number, so the
    /// gap is visible downstream. The returned id is a valid cause only if the event was queued.
    fn emit(
        &mut self,
        actor: Option<u64>,
        world: Option<&WorldId>,
        cause: Option<u64>,
        event: &str,
    ) -> Option<u64> {
        self.seq += 1;
        let ts = self.base_ms + self.start.elapsed().as_millis() as u64;
        let mut line = format!("{{\"seq\":{},\"ts_ms\":{ts}", self.seq);
        if let Some(a) = actor {
            // Peer numbers restart with the process. The start time keeps two boots from
            // looking like the same player.
            let _ = write!(line, ",\"actor\":\"peer-{:x}-{a}\"", self.base_ms);
        }
        if let Some(w) = world {
            let _ = write!(line, ",\"world\":\"{}\"", w.as_str());
        }
        if let Some(c) = cause {
            let _ = write!(line, ",\"cause\":{c}");
        }
        let _ = writeln!(line, ",\"event\":{event}}}");
        if self.tx.as_ref().is_some_and(|tx| tx.try_send(line).is_ok()) {
            Some(self.seq)
        } else {
            self.dropped += 1;
            None
        }
    }

    fn phase(&mut self, actor: u64, cause: Option<u64>, phase: &str) -> Option<u64> {
        let event = format!("{{\"type\":\"session_phase\",\"phase\":\"{phase}\"}}");
        self.emit(Some(actor), None, cause, &event)
    }

    fn choice(&mut self, actor: u64, button: &str) -> Option<u64> {
        let event = format!(
            "{{\"type\":\"dialog_choice\",\"dialog\":\"world_menu\",\"button\":\"{button}\",\"quantity\":null}}"
        );
        self.emit(Some(actor), None, None, &event)
    }

    /// Compare one slot with what was last seen and record the difference.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        peers: &Connections,
        state: &EngineState,
        action: u8,
        slot: usize,
        wire: &[u8],
        failed: bool,
        closed: u64,
    ) {
        for i in (0..LIMIT).filter(|&i| i != slot && closed & (1 << i) != 0) {
            self.sync(peers, state, i, None, "expired");
        }
        if action == 0 && closed & (1 << slot) == 0 {
            self.holdings(peers, state);
            return;
        }
        let mut cause = None;
        if let (3, Some(id)) = (action, self.slots[slot].session) {
            cause = self.request(id, slot, peers.native_logon.is_some(), wire);
            if self.slots[slot].ready {
                self.slots[slot].trigger = cause;
            }
            if failed && !self.slots[slot].ready {
                cause = self.phase(id, self.slots[slot].trigger, "login_denied");
            }
        }
        let ending = match action {
            2 => "disconnected",
            3 if failed => "closed_by_server",
            _ => "expired",
        };
        self.sync(peers, state, slot, cause, ending);
        self.holdings(peers, state);
    }

    /// Reports every bag and balance that changed, also of players who did nothing,
    /// because trades and auctions reach them too.
    fn holdings(&mut self, peers: &Connections, state: &EngineState) {
        for i in 0..LIMIT {
            let player = peers.peers[i]
                .filter(|_| peers.native_spawned[i])
                .and_then(|p| peers.gate.player_id(p))
                .and_then(|p| state.players.get(&p));
            let (Some(player), Some(id)) = (player, self.slots[i].session) else {
                self.slots[i].holds = None;
                continue;
            };
            let bag = ITEMS.map(|raw| {
                let item = ItemId::new(raw.into());
                item.map_or(0, |item| player.inventory.count_of(item))
            });
            let now = (bag, peers.shops[i].credits);
            let world = Some(&player.world_id);
            match self.slots[i].holds {
                None => self.baseline(id, world, now),
                Some(before) if before != now => self.changes(i, id, world, before, now),
                Some(_) => continue,
            }
            self.slots[i].holds = Some(now);
        }
    }

    /// Starting point, so that later changes can be added up.
    fn baseline(&mut self, id: u64, world: Option<&WorldId>, now: ([u32; ITEMS.len()], i32)) {
        let held = ITEMS.iter().zip(now.0).filter(|(_, count)| *count > 0);
        let slots: Vec<String> = held
            .map(|(item, count)| format!("{{\"item\":{item},\"count\":{count}}}"))
            .collect();
        let event = format!(
            "{{\"type\":\"inventory_snapshot\",\"capacity\":null,\"slots\":[{}]}}",
            slots.join(",")
        );
        self.emit(Some(id), world, None, &event);
        let event = format!(
            "{{\"type\":\"property\",\"object\":{{\"kind\":\"economy\",\"key\":\"{CREDITS}\"}},\"name\":\"balance\",\"value\":\"{}\",\"temporal\":true}}",
            now.1
        );
        self.emit(Some(id), world, None, &event);
    }

    fn changes(
        &mut self,
        i: usize,
        id: u64,
        world: Option<&WorldId>,
        before: ([u32; ITEMS.len()], i32),
        now: ([u32; ITEMS.len()], i32),
    ) {
        let asked = self.slots[i]
            .asked
            .filter(|(_, _, at)| at.elapsed() < ATTRIBUTED);
        let cause = asked.and_then(|(_, seq, _)| seq);
        for (n, item) in ITEMS.iter().enumerate() {
            let delta = i64::from(now.0[n]) - i64::from(before.0[n]);
            // Only what the request explains. Refunds and trades stay unknown.
            let reason = match asked.map(|(kind, _, _)| kind) {
                Some(Asked::Edit) if delta > 0 => "harvest",
                Some(Asked::Edit) if delta == -1 => "place",
                Some(Asked::Purchase) if delta > 0 => "purchase",
                _ => "unknown",
            };
            if delta != 0 {
                let event = format!(
                    "{{\"type\":\"inventory_delta\",\"item\":{item},\"delta\":{delta},\"reason\":\"{reason}\"}}"
                );
                let cause = cause.filter(|_| reason != "unknown");
                self.emit(Some(id), world, cause, &event);
            }
        }
        let delta = i64::from(now.1) - i64::from(before.1);
        if delta != 0 {
            let event = format!(
                "{{\"type\":\"currency_delta\",\"currency\":\"{CREDITS}\",\"delta\":{delta}}}"
            );
            let bought = matches!(asked, Some((Asked::Purchase, _, _))) && delta < 0;
            self.emit(Some(id), world, cause.filter(|_| bought), &event);
        }
    }

    /// Only fixed identifiers leave this function, never client text.
    fn request(&mut self, id: u64, slot: usize, native: bool, wire: &[u8]) -> Option<u64> {
        if !native || !self.slots[slot].ready {
            return None;
        }
        let text = match crate::protocol::decode(0, wire) {
            Ok(crate::protocol::Payload::Text(_, text)) => text,
            Ok(crate::protocol::Payload::Update { header, .. })
                if header[0] == 3 && self.slots[slot].world.is_some() =>
            {
                let seq = self.phase(id, None, "edit_requested");
                self.slots[slot].asked = Some((Asked::Edit, seq, Instant::now()));
                return seq;
            }
            _ => return None,
        };
        let has = |action: &str| text.lines().any(|line| line == action);
        if self.slots[slot].world.is_some() {
            if has("action|buy") {
                let seq = self.phase(id, None, "purchase_requested");
                self.slots[slot].asked = Some((Asked::Purchase, seq, Instant::now()));
                return seq;
            }
            return has("action|quit_to_exit")
                .then(|| self.phase(id, None, "world_exit_requested"))
                .flatten();
        }
        if let Some(page) = Page::button(text) {
            return self.choice(
                id,
                match page {
                    Page::Home => "home",
                    Page::Categories => "categories",
                    Page::Busy => "popular",
                    Page::Mine => "mine",
                    Page::Random => "random",
                    Page::Favorites => "favorites",
                },
            );
        }
        if has("action|enter_game") {
            return self.phase(id, None, "menu_requested");
        }
        if has("action|join_request") {
            return self.choice(id, "join");
        }
        if has("action|refresh_item_data") {
            return self.phase(id, None, "catalog_requested");
        }
        None
    }

    fn sync(
        &mut self,
        peers: &Connections,
        state: &EngineState,
        i: usize,
        mut cause: Option<u64>,
        ending: &str,
    ) {
        let session = peers.peers[i]
            .and_then(|p| p.session().ok())
            .map(|s| s.get());
        if let Some(old) = self.slots[i]
            .session
            .filter(|_| self.slots[i].session != session)
        {
            let gone = std::mem::take(&mut self.slots[i]);
            let end = self.phase(old, cause, ending);
            if let Some(world) = gone.world {
                self.emit(Some(old), Some(&world), end, "{\"type\":\"world_leave\"}");
            }
            cause = None;
        }
        let Some(id) = session else { return };
        if self.slots[i].session.is_none() {
            self.slots[i].session = Some(id);
            self.slots[i].trigger = self.phase(id, None, "connected");
        }
        if peers.active[i] && !self.slots[i].ready {
            self.slots[i].ready = true;
            let handoff = peers.native_logon.is_some() && peers.native_names[i].is_none();
            let phase = if handoff { "handoff" } else { "authenticated" };
            cause = self.phase(id, self.slots[i].trigger, phase);
        }

        let body = peers.peers[i]
            .and_then(|p| peers.gate.player_id(p))
            .and_then(|p| state.players.get(&p));
        let world = body.map(|p| p.world_id.clone());
        let tile = body.map_or((0, 0), |p| {
            (p.body.x.max(0.) as u32, p.body.y.max(0.) as u32)
        });
        if world != self.slots[i].world {
            if let Some(old) = self.slots[i].world.take() {
                self.emit(Some(id), Some(&old), cause, "{\"type\":\"world_leave\"}");
            }
            if let Some(new) = &world {
                self.map(state, new);
                let event = format!(
                    "{{\"type\":\"world_enter\",\"x\":{},\"y\":{}}}",
                    tile.0, tile.1
                );
                self.emit(Some(id), Some(new), cause, &event);
            }
            self.slots[i].world = world;
        } else if let Some(at) = world.filter(|_| tile != self.slots[i].tile) {
            let event = format!("{{\"type\":\"move\",\"x\":{},\"y\":{}}}", tile.0, tile.1);
            self.emit(Some(id), Some(&at), None, &event);
        }
        self.slots[i].tile = tile;
    }

    /// Record that a join was refused. The reply bytes alone do not say so.
    pub(super) fn join_refused(&mut self, slot: usize) {
        if let Some(id) = self.slots[slot].session {
            let cause = self.slots[slot].trigger;
            self.emit(
                Some(id),
                None,
                cause,
                "{\"type\":\"condition\",\"key\":\"world_entry\",\"passed\":false}",
            );
        }
    }

    /// One complete authoritative snapshot per world and process.
    fn map(&mut self, state: &EngineState, id: &WorldId) {
        let Some(world) = state.worlds.get(id).filter(|_| !self.mapped.contains(id)) else {
            return;
        };
        let (w, h) = (world.width_tiles(), world.height_tiles());
        let mut event = format!(
            "{{\"type\":\"world_snapshot\",\"width\":{w},\"height\":{h},\"complete\":true,\"cells\":["
        );
        let mut comma = "";
        for y in 0..h {
            for x in 0..w {
                let Some(tile) = world.get_tile(x, y) else {
                    continue;
                };
                for (layer, value) in [
                    ("foreground", u64::from(tile.fg_raw)),
                    ("background", u64::from(tile.bg_raw)),
                ] {
                    if value != 0 {
                        let _ = write!(
                            event,
                            "{comma}{{\"x\":{x},\"y\":{y},\"layer\":\"{layer}\",\"value\":\"{value}\"}}"
                        );
                        comma = ",";
                    }
                }
            }
        }
        event.push_str("]}");
        if self.emit(None, Some(id), None, &event).is_some() {
            self.mapped.insert(id.clone());
        }
    }

    pub(super) fn tick(&mut self, micros: u64, players: usize) {
        self.ticks.0 += 1;
        self.ticks.1 += micros;
        self.ticks.2 = self.ticks.2.max(micros);
        if self.ticks.3.elapsed() >= TICK_REPORT {
            self.flush_ticks(players);
        }
    }

    fn flush_ticks(&mut self, players: usize) {
        let (n, sum, max, _) = self.ticks;
        if let Some(mean) = sum.checked_div(n) {
            let event = format!(
                "{{\"type\":\"server_tick\",\"ticks\":{n},\"mean_us\":{mean},\"max_us\":{max},\"players\":{players}}}",
            );
            self.emit(None, None, None, &event);
        }
        self.ticks = (0, 0, 0, Instant::now());
    }

    /// Record remaining peers as ended by shutdown, then wait for the file to reach disk.
    pub(super) fn finish(mut self, peers: &Connections, state: &EngineState) {
        self.flush_ticks(state.players.len());
        for i in 0..LIMIT {
            self.sync(peers, state, i, None, "server_stopped");
        }
        drop(self.tx.take());
        let written = self.writer.take().map(JoinHandle::join);
        if self.dropped > 0 || !matches!(written, Some(Ok(Ok(())))) {
            eprintln!("research telemetry incomplete, dropped={}", self.dropped);
        }
    }
}
