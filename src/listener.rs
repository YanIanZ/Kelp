//! Unix-only QA listener. The ENet child has no access to account data via IPC.
pub(crate) mod abilities;
mod about;
mod achievements;
mod announce;
mod arrivals;
mod blocks;
mod boards;
mod browsers;
mod cards;
mod cases;
mod codes;
mod colors;
mod cove;
mod cracks;
pub(crate) mod decor;
mod dialogs;
mod diary;
mod dice;
mod door;
pub(crate) mod effects;
mod essentials;
mod events;
mod exposure;
mod farm;
mod farmables;
mod fishing;
mod forging;
mod gauge;
mod generated;
mod greeting;
mod ground;
mod guilds;
mod helper;
mod hub;
mod kitchen;
pub(crate) mod ledger;
mod lines;
mod lockers;
mod locks;
mod mail;
mod menus;
mod missions;
mod mixing;
mod observers;
mod passage;
mod persona;
mod personal;
mod pets;
mod player;
mod providers;
mod questions;
mod records;
mod research;
mod sewing;
mod shop;
mod signs;
mod sky;
mod sounds;
mod steam;
mod tools;
mod trading;
mod vending;
mod wardrobe;
mod wares;
mod wealth;
use player::Checkpoint;
mod store;
mod studio;
mod synth;
pub(crate) mod terrain;
mod worms;
use crate::logon::directory::{destination, Directory, Known as Menu, Page};
use crate::{
    accounts,
    admission::{Admission, Peer},
    auth::Sessions,
};
use comfort::prelude::*;
use std::{
    collections::VecDeque,
    io,
    os::unix::fs::MetadataExt,
    path::Path,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use store::Store;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    process::{ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot, Semaphore},
    task::JoinSet,
    time::timeout,
};

pub(crate) use ground::{write as write_objects, Objects};
pub(crate) use signs::Attachments;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 64;
/// How long the helper may say nothing, at the start and while players are there. One that died is noticed at
/// once, because its pipe closes, so this is only for one that hangs. A machine that is far too
/// busy can stand still for some seconds, and that should not end the game for everybody.
const SILENCE: Duration = Duration::from_secs(20);
/// Clients of the control socket whose request is being read at the same time.
const READERS: usize = 16;
const READ_DEADLINE: Duration = Duration::from_secs(2);
/// Leaves room in one reply for a large packet and everyone's avatars.
const MAX_BEFORE_ARRIVAL: u8 = 64;
const PAUSE: Duration = Duration::from_millis(100);

pub(crate) struct Verified(AccountId, String);
impl Verified {
    pub(crate) fn id(&self) -> AccountId {
        self.0
    }
}
/// How long the loop worked on single events. Waiting for one does not count.
#[derive(Clone, Copy, Debug, Default)]
struct Pace {
    events: u64,
    over_10_ms: u64,
    over_50_ms: u64,
    slowest: Duration,
    /// Fastest accepted movement of any player over a second, in tiles.
    across: f32,
    up: f32,
    down: f32,
}

/// Distance of one player since a step. The peaks tell what limits on speed would
/// have to allow. They name nobody.
#[derive(Clone, Copy, Default)]
struct Stride {
    since: u64,
    across: f32,
    up: f32,
    down: f32,
}
impl Stride {
    fn note(&mut self, pace: &mut Pace, tick: u64, hz: u64, (dx, dy): (f32, f32)) {
        if tick >= self.since + hz {
            *self = Self {
                since: tick,
                ..Self::default()
            };
        }
        self.across += dx.abs();
        self.up += (-dy).max(0.);
        self.down += dy.max(0.);
        pace.across = pace.across.max(self.across);
        pace.up = pace.up.max(self.up);
        pace.down = pace.down.max(self.down);
    }
}
impl Pace {
    fn note(&mut self, took: Duration) {
        self.events += 1;
        self.over_10_ms += u64::from(took > Duration::from_millis(10));
        self.over_50_ms += u64::from(took > Duration::from_millis(50));
        self.slowest = self.slowest.max(took);
    }
}

/// What an account keeps outside of worlds, read with its login, the number of that login,
/// and how many letters were not read.
type Kept = (
    Option<Checkpoint>,
    dialogs::Style,
    u64,
    crate::players::Persona,
    usize,
);
struct Known {
    id: AccountId,
    name: String,
    point: Option<Checkpoint>,
    style: dialogs::Style,
    persona: crate::players::Persona,
    unread: usize,
    login: u64,
}
/// Grants that clients keep to log in again without a form, one for each account.
type Remembered = Arc<std::sync::Mutex<Sessions>>;

enum Control {
    Login(Verified, Box<Kept>, oneshot::Sender<Option<SecretValue>>),
    /// Ends sessions of logins up to a number.
    Logout(AccountId, u64, oneshot::Sender<()>),
}

async fn write_ticket(socket: &mut UnixStream, token: &SecretValue) -> Result<()> {
    let bytes = token.expose_bytes();
    socket.write_u8(u8::try_from(bytes.len())?).await?;
    socket.write_all(bytes).await?;
    Ok(())
}

async fn game_ticket(
    store: &Store,
    tx: &mpsc::Sender<Control>,
    verified: Verified,
    login: u64,
) -> Result<SecretValue> {
    let (send, recv) = oneshot::channel();
    let id = verified.id();
    let (point, style) = (store.checkpoint(id).await?, store.style(id).await?);
    let unread = store.mailbox(id).await?.unread();
    let kept = (point, style, login, store.persona(id).await?, unread);
    tx.send(Control::Login(verified, Box::new(kept), send))
        .await
        .map_err(|_| "listener stopped")?;
    Ok(recv.await?.ok_or("login rejected")?)
}

/// Like operation 3, but says why it refuses.
const EXPLAINED: u8 = 7;
const UNKNOWN_ACCOUNT: u8 = 1;
const WRONG_PASSWORD: u8 = 2;

enum Request {
    Password {
        register: bool,
        remember: bool,
        /// A refusal is followed by one byte with its reason.
        explain: bool,
        name: String,
        password: SecretValue,
    },
    Refresh(SecretValue),
    Logout(SecretValue),
    /// A name and the grant its client kept.
    Resume(String, SecretValue),
}

// The private socket has one bounded request per connection. Reading it needs no
// shared state, so a slow client only delays itself.
async fn read_request(socket: &mut UnixStream) -> Result<Request> {
    let mut header = [0; 3];
    socket.read_exact(&mut header).await?;
    let versioned = header[0] == 0xff;
    if versioned {
        if header[1] != 1 {
            return Err("unsupported control version".into());
        }
        header[0] = header[2];
        socket.read_exact(&mut header[1..]).await?;
    }
    let [op, n, p] = header;
    if (op == 4 || (versioned && op == 5)) && n == 0 && (1..=128).contains(&p) {
        let mut bytes = vec![0; p as usize];
        socket.read_exact(&mut bytes).await?;
        let token = SecretValue::new(bytes);
        return Ok(if op == 5 {
            Request::Logout(token)
        } else {
            Request::Refresh(token)
        });
    }
    if versioned && op == 6 && (3..=20).contains(&n) && (1..=128).contains(&p) {
        let (mut name, mut grant) = (vec![0; n as usize], vec![0; p as usize]);
        socket.read_exact(&mut name).await?;
        socket.read_exact(&mut grant).await?;
        return Ok(Request::Resume(
            String::from_utf8(name)?,
            SecretValue::new(grant),
        ));
    }
    if !(matches!(op, 1..=3) || versioned && op == EXPLAINED)
        || !(3..=20).contains(&n)
        || !(12..=128).contains(&p)
    {
        return Err("bad request".into());
    }
    let mut name = vec![0; n as usize];
    let mut password = vec![0; p as usize];
    socket.read_exact(&mut name).await?;
    socket.read_exact(&mut password).await?;
    Ok(Request::Password {
        register: op == 1,
        remember: matches!(op, 3 | EXPLAINED),
        explain: op == EXPLAINED,
        password: SecretValue::new(password),
        name: String::from_utf8(name)?,
    })
}

fn locked(vault: &Remembered) -> Result<std::sync::MutexGuard<'_, Sessions>> {
    vault.lock().map_err(|_| "remembered logins".into())
}

/// Shared by all requests of the control socket.
struct Desk<'a> {
    store: &'a Store,
    tx: mpsc::Sender<Control>,
    worker: Arc<Semaphore>,
    browsers: browsers::Browsers,
    remembered: Option<Remembered>,
    /// A logout was accepted but is not confirmed. The client must not be told that
    /// its session is unknown.
    unconfirmed: bool,
}

// Browser tokens, remembered grants and game tickets belong to separate vaults.
async fn answer(socket: &mut UnixStream, request: Request, desk: &mut Desk<'_>) -> Result<()> {
    let (store, tx) = (desk.store, &desk.tx);
    let (register, remember, explain, name, password) = match request {
        Request::Password {
            register,
            remember,
            explain,
            name,
            password,
        } => (register, remember, explain, name, password),
        Request::Logout(token) => {
            let (id, login) = desk.browsers.ending(&token)?;
            desk.unconfirmed = true;
            let (reply, done) = oneshot::channel();
            let permit = tx.reserve().await.map_err(|_| "listener stopped")?;
            desk.browsers.forget(id);
            permit.send(Control::Logout(id, login, reply));
            done.await?;
            socket.write_u8(1).await?;
            return Ok(());
        }
        Request::Refresh(old) => {
            let (id, login, rotated) = desk.browsers.rotate(&old)?;
            let name = store.name(id).await?;
            let ticket = game_ticket(store, tx, Verified(id, name), login).await?;
            write_ticket(socket, &ticket).await?;
            return write_ticket(socket, &rotated).await;
        }
        Request::Resume(name, grant) => {
            let vault = desk.remembered.as_ref().ok_or("nothing is remembered")?;
            let id = locked(vault)?.authorize(&grant, Permission::GameplayConnect)?;
            if !name.eq_ignore_ascii_case(&store.name(id).await?) {
                return Err("remembered login of another account".into());
            }
            // Spent now, unless a logout or ban was faster.
            if !locked(vault)?.logout(&grant)? {
                return Err("remembered login was used".into());
            }
            let login = desk.browsers.next();
            return write_ticket(socket, &desk.browsers.remember(id, login)?).await;
        }
    };
    if explain && !store.exists(&name).await? {
        socket.write_all(&[0, UNKNOWN_ACCOUNT]).await?;
        return Ok(());
    }
    let account = match store
        .authenticate(register, name, password, &desk.worker)
        .await
    {
        // A busy or broken store says nothing about the password.
        Err(e) if explain && store::is_wrong_password(e.as_ref()) => {
            socket.write_all(&[0, WRONG_PASSWORD]).await?;
            return Ok(());
        }
        other => other?,
    };
    if let Some(verified) = account {
        let id = verified.id();
        if let Some(vault) = &desk.remembered {
            locked(vault)?.revoke_account(id);
        }
        let login = desk.browsers.next();
        let ticket = game_ticket(store, tx, verified, login).await?;
        let browser_token = if remember {
            Some(desk.browsers.remember(id, login)?)
        } else {
            desk.browsers.forget(id);
            None
        };
        write_ticket(socket, &ticket).await?;
        if let Some(token) = &browser_token {
            write_ticket(socket, token).await?;
        }
    } else {
        socket.write_u8(1).await?;
    }
    Ok(())
}

/// Tells a client that nothing was done.
fn refuse(socket: &UnixStream, request_explains: bool) {
    let refusal: &[u8] = if request_explains { &[0, 0] } else { &[0] };
    let _ = socket.try_write(refusal);
}

/// Answers one request in time. Zero means refused. Without any answer the client
/// cannot know what happened, which is the truth about an unconfirmed logout.
async fn serve(mut socket: UnixStream, request: Request, desk: &mut Desk<'_>, limit: Duration) {
    desk.unconfirmed = false;
    let explain = matches!(request, Request::Password { explain: true, .. });
    let result = timeout(limit, answer(&mut socket, request, desk)).await;
    if !desk.unconfirmed && !matches!(result, Ok(Ok(()))) {
        refuse(&socket, explain);
    }
    if let Some(text) = desk.browsers.unsaved() {
        if desk.store.save_logins(&text).await.is_err() {
            eprintln!("qa kept logins could not be stored");
        }
    }
}

/// Reads one request, or refuses the client. The pause keeps a client that sends
/// nothing useful from occupying the server.
async fn receive(mut socket: UnixStream) -> Option<(UnixStream, Request)> {
    if let Ok(Ok(request)) = timeout(READ_DEADLINE, read_request(&mut socket)).await {
        return Some((socket, request));
    }
    let _ = socket.try_write(&[0]);
    drop(socket);
    tokio::time::sleep(PAUSE).await;
    None
}

async fn control(listener: UnixListener, mut desk: Desk<'_>) -> Result<()> {
    let mut readers = JoinSet::new();
    let mut lines = lines::Lines::new();
    loop {
        // Requests are read side by side but answered one after another. Before each answer
        // everybody who is there gets in line, but no more than that, so answers go on.
        for _ in 0..2 * READERS {
            tokio::select! {
                biased;
                Some(read) = readers.join_next() => {
                    let Ok(Some((socket, request))) = read else {
                        continue;
                    };
                    let token = !matches!(request, Request::Password { .. });
                    if let Err((socket, request)) = lines.join((socket, request), token) {
                        let explain = matches!(request, Request::Password { explain: true, .. });
                        refuse(&socket, explain);
                    }
                }
                accepted = listener.accept(), if readers.len() < READERS => {
                    if let Ok((socket, _)) = accepted {
                        readers.spawn(receive(socket));
                    } else {
                        // For example too many open files. Players who are connected
                        // keep playing.
                        eprintln!("qa control socket could not accept");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                () = std::future::ready(()), if !lines.is_empty() => break,
            }
        }
        if let Some((socket, request)) = lines.next() {
            serve(socket, request, &mut desk, Duration::from_secs(10)).await;
            tokio::time::sleep(PAUSE).await;
        }
    }
}

struct Connections {
    gate: Admission,
    peers: [Option<Peer>; LIMIT],
    active: [bool; LIMIT],
    last: [Option<u64>; LIMIT],
    respawn_after: [u64; LIMIT],
    /// The simulation step the current event belongs to.
    tick: u64,
    journeys: essentials::Journeys,
    native_logon: Option<Arc<[u8]>>,
    catalog: Option<Arc<[u8]>>,
    catalog_sent: [bool; LIMIT],
    /// Checksum of the seed diary that each client has.
    books: [Option<u32>; LIMIT],
    native_spawned: [bool; LIMIT],
    names: VecDeque<Known>,
    pace: Pace,
    gauges: gauge::Gauges,
    strides: [Stride; LIMIT],
    leashes: [Leash; LIMIT],
    points: [Option<Checkpoint>; LIMIT],
    /// The checkpoint block that each player touched last. It counts until they leave the world.
    touched: [Option<(WorldId, (u32, u32))>; LIMIT],
    save_after: [u64; LIMIT],
    pending: Option<(AccountId, Checkpoint)>,
    /// Checkpoints and dialog styles on their way to the store.
    saving: Vec<personal::Saving>,
    backups: Option<ledger::backups::Backups>,
    arrivals: Vec<arrivals::Arrival>,
    /// Who has logged in, in a world or not.
    accounts: [Option<AccountId>; LIMIT],
    styles: [dialogs::Style; LIMIT],
    entering: store::Bag,
    /// Trees and signs of the world that is being entered.
    attachments: Attachments,
    /// The weather of a world that somebody enters, and what the players in each one see.
    sky: sky::Air,
    skies: std::collections::BTreeMap<WorldId, sky::Air>,
    /// What lies in that world.
    objects: Objects,
    grounds: ground::Grounds,
    dialogs: [dialogs::Editor; LIMIT],
    cards: cards::Cards,
    hub: hub::Hub,
    ledger: ledger::Ledger,
    questions: Vec<questions::Question>,
    lookups: Arc<Semaphore>,
    unconfirmed: Vec<tools::Unconfirmed>,
    boiler: steam::Boiler,
    shops: [shop::Shop; LIMIT],
    writers: [Option<AccountId>; LIMIT],
    tool_after: [u64; LIMIT],
    cracks: cracks::Cracks,
    farm: farm::Farm,
    /// What the players in worlds wear.
    worn: [crate::inventory::Outfit; LIMIT],
    /// What the players in the slots have chosen about themselves.
    personas: [crate::players::Persona; LIMIT],
    /// When the current visit of a player began.
    since: [Option<Instant>; LIMIT],
    /// When a client gets its menu although it has not asked for it. Zero if it has one.
    menu_due: [u64; LIMIT],
    directory: Directory,
    /// Where clients connect a second time, if they have to.
    redirect: Option<std::net::SocketAddrV4>,
    door: door::Door,
    /// Other machines are served, by addresses inside a tunnel.
    tunnel: bool,
    remembered: Option<Remembered>,
    native_names: [Option<String>; LIMIT],
}

impl Connections {
    fn report(&self, seconds: u64) -> String {
        let players = self.writers.iter().flatten().count();
        let storage = self.ledger.gauges();
        let network = if self.tunnel { "tunnel" } else { "loopback" };
        self.gauges
            .report(seconds, players, (network, self.door.refused), &storage)
    }

    /// The only place that issues game tickets, for passwords and remembered
    /// logins alike. Banned accounts get none.
    fn admit(&mut self, verified: Verified, kept: Kept, now: u64) -> Option<SecretValue> {
        let id = verified.id();
        if self.hub.banned(id, now) {
            eprintln!("qa login refused account={} reason=ban", id.get());
            return None;
        }
        let name = verified.1.clone();
        let ticket = self.gate.local_ticket(verified).ok()?;
        self.names.retain(|k| k.id != id);
        if self.names.len() == LIMIT {
            self.names.pop_front();
        }
        self.names.push_back(Known {
            id,
            name,
            point: kept.0,
            style: kept.1,
            login: kept.2,
            persona: kept.3,
            unread: kept.4,
        });
        Some(ticket)
    }

    fn forget(&mut self, state: &mut EngineState, i: usize) {
        self.clock_out(i);
        self.leave_trade(i);
        self.journeys.take(i);
        if let Some(account) = self.accounts[i] {
            self.hub.heard_from.remove(&account);
        }
        if let Some(peer) = self.peers[i].take() {
            let _ = self.gate.disconnect(state, peer);
        }
        self.active[i] = false;
        self.last[i] = None;
        self.respawn_after[i] = 0;
        self.save_after[i] = 0;
        self.points[i] = None;
        self.touched[i] = None;
        self.strides[i] = Stride::default();
        self.leashes[i] = Leash::default();
        self.accounts[i] = None;
        self.door.leave(i);
        self.styles[i] = dialogs::Style::default();
        self.personas[i] = Default::default();
        self.arrivals.retain(|a| a.slot() != i);
        self.questions.retain(|q| q.slot() != i);
        self.catalog_sent[i] = false;
        self.books[i] = None;
        self.menu_due[i] = 0;
        self.native_spawned[i] = false;
        self.hub.disconnect(i, self.writers[i].take());
        self.shops[i] = shop::Shop::default();
        self.dialogs[i] = dialogs::Editor::default();
        self.tool_after[i] = 0;
        self.native_names[i] = None;
    }

    /// Limits by the address a connection comes from, and by session after the login.
    fn screen(
        &mut self,
        shield: &ShieldEngine,
        action: u8,
        slot: usize,
        wire: &[u8],
        now: u64,
    ) -> ComfortResult<()> {
        let unknown = || ComfortError::unauthorized("connection without an address");
        if action == 1 {
            let from: [u8; 4] = wire.try_into().map_err(|_| unknown())?;
            let active = &self.active;
            return self.door.connect(slot, from.into(), |i| !active[i], now);
        }
        if action != 3 {
            return Ok(());
        }
        let source = self.door.address(slot).ok_or_else(unknown)?;
        match action {
            3 if self.active[slot] => {
                let peer =
                    self.peers[slot].ok_or_else(|| ComfortError::unauthorized("unknown peer"))?;
                shield.check_authenticated_session(peer.session()?, source, 1, now)
            }
            3 => shield.check_pre_auth(source, 1, now),
            _ => Ok(()),
        }
    }

    /// The answer to a login that was accepted.
    fn accepted(&self, i: usize, acceptance: &[u8]) -> ComfortResult<Arc<[u8]>> {
        // With the right checksum clients do not ask for the diary again and again.
        let book = crate::logon::checksum(&self.book(self.account_of(i)?));
        let acceptance = &crate::logon::with_book(acceptance, book);
        let identity = self.own_identity(i)?;
        let secured = crate::logon::account_secured();
        Ok(crate::logon::ordered_packets(&[acceptance, &identity, &secured]).into())
    }
    fn own_identity(&self, i: usize) -> ComfortResult<Vec<u8>> {
        let missing = || ComfortError::not_found("verified account name");
        let name = self.native_names[i].as_deref().ok_or_else(missing)?;
        self.identity(self.account_of(i)?, name)
    }
    fn account_of(&self, i: usize) -> ComfortResult<AccountId> {
        let peer = self.peers[i].ok_or_else(|| ComfortError::unauthorized("missing peer"))?;
        self.gate.authorize(peer, Permission::GameplayConnect)
    }

    /// Everything a client needs before it can choose a world.
    pub(super) async fn arrive(
        &mut self,
        state: &EngineState,
        i: usize,
    ) -> ComfortResult<Arc<[u8]>> {
        self.menu_due[i] = 0;
        let account = self.account_of(i)?;
        let (bag, credits, _) = self.ledger.bag(account).await?;
        let mut slots = vec![(18, 1), (32, 1)];
        let goods = bag.iter().filter(|(item, _)| !matches!(item, 18 | 32));
        slots.extend(goods.map(|(item, n)| (*item, u8::try_from(*n).unwrap_or(u8::MAX))));
        slots.resize(slots.len().max(ledger::SLOTS), (0, 0));
        let bag = crate::logon::bag_frame(&slots)
            .ok_or_else(|| ComfortError::validation("inventory wire bounds"))?;
        let credits = crate::logon::credits(credits);
        let flags = crate::logon::features();
        let (pearls, vouchers) = (crate::logon::pearls(), crate::logon::vouchers());
        let book = self.fresh_book(i, account).unwrap_or_default();
        let menu = self.world_page(state, i, account, Page::Home);
        let asked = self.where_to();
        // The name came with the answer to the login.
        let all = [
            &credits, &pearls, &vouchers, &bag, &flags, &book, &menu, &asked,
        ];
        let all: Vec<&[u8]> = all
            .into_iter()
            .filter(|p| !p.is_empty())
            .map(|p| &p[..])
            .collect();
        Ok(crate::logon::ordered_packets(&all).into())
    }

    /// The menu of worlds for a verified slot, even if the client never joins a world.
    fn native_menu(&self, state: &EngineState, i: usize) -> ComfortResult<Arc<[u8]>> {
        let account = self.account_of(i)?;
        let menu = self.world_page(state, i, account, Page::Home);
        let asked = self.where_to();
        if self.remembered.is_some() {
            return Ok(crate::logon::ordered_packets(&[&menu, &asked]).into());
        }
        let identity = self.own_identity(i)?;
        Ok(crate::logon::ordered_packets(&[&identity, &menu, &asked]).into())
    }
    fn world_page(&self, state: &EngineState, i: usize, account: AccountId, page: Page) -> Vec<u8> {
        let known = Menu {
            favorites: self.personas[i].favorites(),
            visited: self.hub.standings.visits(account),
            seed: ledger::now_ms(),
        };
        self.directory.menu(state, account, page, known)
    }
    /// What the original says above its menu of worlds.
    fn where_to(&self) -> Vec<u8> {
        let online = self.accounts.iter().flatten().count();
        crate::logon::console(&format!(
            "Where would you like to go? (`w{online}`` online)"
        ))
    }

    fn identity(&self, account: AccountId, name: &str) -> ComfortResult<Vec<u8>> {
        let internal = || ComfortError::internal("remembered logins");
        let mut resume = String::new();
        if let Some(vault) = &self.remembered {
            let grant = vault
                .lock()
                .map_err(|_| internal())?
                .issue_verified(account)?;
            let text = std::str::from_utf8(grant.expose_bytes()).map_err(|_| internal())?;
            resume = format!("K1.{text}");
        }
        Ok(crate::logon::account_identity(name, &resume))
    }

    /// Ends sessions, unused tickets, handoffs and what the client has kept.
    fn revoke(&mut self, account: AccountId) {
        self.gate.revoke_account(account);
        self.names.retain(|k| k.id != account);
        if let Some(Ok(mut vault)) = self.remembered.as_ref().map(|v| v.lock()) {
            vault.revoke_account(account);
        }
    }
    /// A logout of an earlier login leaves later ones alone.
    fn log_out(&mut self, account: AccountId, login: u64) {
        let newer = |k: &Known| k.id == account && k.login > login;
        if !self.names.iter().any(newer) {
            self.revoke(account);
        }
    }

    fn respawn(
        &mut self,
        state: &mut EngineState,
        i: usize,
        id: PlayerId,
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        let world = &state
            .players
            .get(&id)
            .ok_or_else(|| ComfortError::not_found("player"))?
            .world_id;
        let point = self.points[i]
            .as_ref()
            .and_then(|p| p.position(state, world));
        let pos = match self.touched_point(state, i, world).or(point) {
            Some(p) => Some(p),
            None => terrain::safe_position(state, world, Some(id))?,
        };
        let Some((x, y)) = pos else {
            return Ok(Arc::from([]));
        };
        state.teleport_player(id, x, y)?;
        self.respawn_after[i] =
            tick.saturating_add(u64::from(state.config.engine.tick_rate_hz.max(1)) * 2);
        self.last[i] = Some(tick);
        Ok(crate::logon::reposition(id.get() as u32, x, y).into())
    }

    /// Begins to store where a player stands. They are told once it is stored.
    fn checkpoint(&mut self, state: &EngineState, i: usize, account: AccountId) -> Arc<[u8]> {
        let no = |text| Arc::from(crate::logon::console(text));
        if self.tick < self.save_after[i] || self.saves_point(account) {
            return no("Wait before saving another checkpoint.");
        }
        let here = self.peers[i].and_then(|peer| self.gate.player_id(peer));
        let Some(point) = here.and_then(|id| Checkpoint::capture(state, id)) else {
            return no("Stand on safe ground to save a checkpoint.");
        };
        let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
        self.save_after[i] = self.tick.saturating_add(hz * 5);
        self.pending = Some((account, point));
        Arc::from([])
    }

    fn leave_to_menu(
        &mut self,
        state: &mut EngineState,
        i: usize,
        peer: Peer,
    ) -> ComfortResult<Arc<[u8]>> {
        self.gate.leave_world(state, peer)?;
        self.native_spawned[i] = false;
        self.leave_trade(i);
        self.clock_out(i);
        self.hub.disconnect(i, self.writers[i].take());
        self.shops[i] = shop::Shop::default();
        self.dialogs[i] = dialogs::Editor::default();
        self.tool_after[i] = 0;
        self.last[i] = None;
        self.native_menu(state, i)
    }

    fn event(
        &mut self,
        state: &mut EngineState,
        action: u8,
        i: usize,
        wire: &[u8],
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        match action {
            0 => return Ok(Arc::from([])),
            1 => {
                self.peers[i] = Some(self.gate.connect(i as u32)?);
                return Ok(Arc::from([1, 0, 0, 0, 0]));
            }
            2 => {
                self.forget(state, i);
                return Ok(Arc::from([]));
            }
            _ => {}
        }
        let peer = self.peers[i].ok_or_else(|| ComfortError::unauthorized("unknown slot"))?;
        let player = if self.active[i] {
            if self.native_logon.is_some() && !self.native_spawned[i] {
                let (account, payload) = self.gate.receive(peer, 0, wire)?;
                if let crate::protocol::Payload::Text(_, text) = payload {
                    if let Some(page) = Page::button(text) {
                        return Ok(self.world_page(state, i, account, page).into());
                    }
                    if let Some(reply) = self.answer_diary(i, account, text) {
                        return Ok(reply);
                    }
                    if text.lines().any(|line| line == "action|enter_game") {
                        return self.native_menu(state, i);
                    }
                    if text.lines().any(|line| line == "action|join_request") {
                        let Some(world_id) =
                            destination(text).filter(|id| self.directory.allowed(id, account))
                        else {
                            return Ok(crate::logon::failed_entry().into());
                        };
                        let Some((x, y)) = self.points[i]
                            .as_ref()
                            .and_then(|p| p.position(state, &world_id))
                            .or(terrain::safe_position(state, &world_id, None)?)
                        else {
                            return Ok(crate::logon::failed_entry().into());
                        };
                        let Some(begin) = terrain::birthplace(state, &world_id, (x, y)) else {
                            return Ok(crate::logon::failed_entry().into());
                        };
                        let player =
                            self.gate
                                .spawn(state, peer, world_id.clone(), begin.0, begin.1)?;
                        terrain::shrink(state, player)?;
                        if begin != (x, y + terrain::HEIGHT - terrain::ENTRY) {
                            state.teleport_player(player, x, y)?;
                        }
                        player::equip(state, player)?;
                        for &(item, qty) in &self.entering {
                            if !matches!(item, 18 | 32) {
                                state.players.get_mut(&player).unwrap().inventory.try_add(
                                    &state.items,
                                    ItemId::new(item.into()).unwrap(),
                                    qty,
                                )?;
                            }
                        }
                        let id = u32::try_from(player.get())
                            .map_err(|_| ComfortError::limit_exceeded("player id"))?;
                        let (account_name, badge) = self
                            .tag(i)
                            .ok_or_else(|| ComfortError::not_found("verified account name"))?;
                        let reply = crate::logon::world_entry(
                            &state.worlds[&world_id],
                            id,
                            (&account_name, badge),
                            (x, y),
                            &state.players[&player].inventory,
                            (
                                &self.attachments,
                                &self.objects,
                                &self.worn[i],
                                &self.mood_of(account),
                                self.sky.number,
                            ),
                        )?;
                        if self.hub.standings.visit(account, world_id.as_str()) {
                            self.keep_standings();
                        }
                        self.directory.entered(world_id, account);
                        self.native_spawned[i] = true;
                        self.touched[i] = None;
                        return Ok(reply.into());
                    }
                    if text.lines().any(|line| line == "action|refresh_item_data")
                        && !self.catalog_sent[i]
                    {
                        if self.catalog_sent.iter().filter(|sent| **sent).count() >= 2 {
                            return Err(ComfortError::limit_exceeded("QA catalog transfer slots"));
                        }
                        self.catalog_sent[i] = true;
                        if let Some(packet) = &self.catalog {
                            return Ok(packet.clone());
                        }
                    }
                }
                return Ok(Arc::from([]));
            }
            if self.native_spawned[i] {
                let (account, payload) = self.gate.receive(peer, 0, wire)?;
                match payload {
                    crate::protocol::Payload::Update { header, extra }
                        if header[0] == 7 && extra.is_empty() && header[12] & 8 == 0 =>
                    {
                        let x = u32::from_le_bytes(header[44..48].try_into().unwrap());
                        let y = u32::from_le_bytes(header[48..52].try_into().unwrap());
                        if self
                            .gate
                            .player_id(peer)
                            .is_some_and(|id| terrain::at_exit(state, id, x, y))
                        {
                            return self.leave_to_menu(state, i, peer);
                        }
                        return Ok(Arc::from([]));
                    }
                    crate::protocol::Payload::Update { header, .. } if header[0] == 0 => {
                        self.grounds.left[i] = header[12] & 0x10 != 0;
                    }
                    crate::protocol::Payload::Text(_, text) => {
                        let mut actions =
                            text.lines().filter_map(|line| line.strip_prefix("action|"));
                        return match (actions.next(), actions.next()) {
                            (Some("quit_to_exit"), None) => self.leave_to_menu(state, i, peer),
                            (Some("respawn" | "respawn_spike"), None)
                                if tick >= self.respawn_after[i] =>
                            {
                                let id = self
                                    .gate
                                    .player_id(peer)
                                    .ok_or_else(|| ComfortError::not_found("player"))?;
                                self.respawn(state, i, id, tick)
                            }
                            (Some("input"), None)
                                if text.lines().any(|l| {
                                    matches!(l, "|text|/checkpoint" | "text|/checkpoint")
                                }) =>
                            {
                                self.tick = tick;
                                Ok(self.checkpoint(state, i, account))
                            }
                            (Some("quit"), None) => {
                                Err(ComfortError::unauthorized("peer requested disconnect"))
                            }
                            _ => Ok(Arc::from([])),
                        };
                    }
                    _ => return Ok(Arc::from([])),
                }
            }
            if self.native_spawned[i] {
                return self.walk(state, i, peer, wire, tick);
            }
            // Keep one authoritative movement per simulation step.
            if self.last[i] == Some(tick) {
                return Ok(Arc::from([]));
            }
            let before = self
                .gate
                .player_id(peer)
                .and_then(|id| Some(state.players.get(&id)?.body));
            let id = self.gate.movement(state, peer, 0, wire)?;
            self.last[i] = Some(tick);
            if let (Some(a), Some(b)) = (before, state.players.get(&id).map(|p| p.body)) {
                let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                self.strides[i].note(&mut self.pace, tick, hz, (b.x - a.x, b.y - a.y));
            }
            id
        } else {
            let (account, redirected) = if self.redirect.is_some() {
                self.gate.redirected_login(peer, wire)?
            } else {
                (self.gate.login(peer, 0, wire)?, false)
            };
            if let Some(response) = &self.native_logon {
                self.active[i] = true;
                let (name, point, style, persona, unread) = self
                    .names
                    .iter()
                    .find(|k| k.id == account)
                    .map(|k| {
                        (
                            k.name.clone(),
                            k.point.clone(),
                            k.style.clone(),
                            k.persona.clone(),
                            k.unread,
                        )
                    })
                    .ok_or_else(|| ComfortError::not_found("verified account name"))?;
                if let Some(address) = self.redirect.filter(|_| !redirected) {
                    let token = self.gate.redirect(peer)?;
                    let identity = self.identity(account, &name)?;
                    let redirect = crate::logon::redirect(address, &token, &name);
                    return Ok(crate::logon::ordered_packets(&[&identity, &redirect]).into());
                }
                self.points[i] = point;
                self.styles[i] = style;
                self.personas[i] = persona;
                self.accounts[i] = Some(account);
                self.native_names[i] = Some(name);
                if unread > 0 && self.hub.features.social {
                    let text = format!("New letters: {unread}. Type `w/mail`` to read them.");
                    self.hub.push(1 << i, crate::logon::console(&text));
                }
                // Clients ask for the rest with enter_game. Those that got the menu at once
                // skipped it, and with it the end of the tutorial. The delay is for clients
                // that never ask.
                let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
                self.menu_due[i] = tick.saturating_add(hz * 3 / 2).max(1);
                return self.accepted(i, response);
            }
            let id = self
                .gate
                .spawn(state, peer, WorldId::parse("KELP")?, 4., 5.)?;
            self.active[i] = true;
            id
        };
        let body = &state.players[&player].body;
        let mut movement = vec![0; 61];
        movement[0] = 4;
        let id =
            u32::try_from(player.get()).map_err(|_| ComfortError::limit_exceeded("player id"))?;
        movement[8..12].copy_from_slice(&id.to_le_bytes());
        movement[28..32].copy_from_slice(&(body.x * 32.).to_le_bytes());
        movement[32..36].copy_from_slice(&(body.y * 32.).to_le_bytes());
        Ok(movement.into())
    }

    /// Takes over where a stock client shows its player. The answer is for the others in
    /// the world. The player hears of it only if the server disagrees.
    fn walk(
        &mut self,
        state: &mut EngineState,
        i: usize,
        peer: Peer,
        wire: &[u8],
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        self.gate.authorize(peer, Permission::GameplayConnect)?;
        let Ok((x, y)) = crate::motion::coordinates(wire) else {
            return Ok(Arc::from([]));
        };
        let missing = || ComfortError::not_found("player");
        let id = self.gate.player_id(peer).ok_or_else(missing)?;
        let from = state.players.get(&id).ok_or_else(missing)?.body;
        let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
        let (dx, dy) = (x - from.x, y - from.y);
        let near = self.leashes[i].allows(tick, hz, dx.hypot(dy));
        if !near || terrain::walk(state, id, x, y).is_err() {
            // Ignoring it would leave both sides apart for good.
            if tick < self.leashes[i].told {
                return Ok(Arc::from([]));
            }
            self.leashes[i].told = tick + hz.div_ceil(4);
            let packet = crate::logon::reposition(id.get() as u32, from.x, from.y);
            return Ok(packet.into());
        }
        self.strides[i].note(&mut self.pace, tick, hz, (dx, dy));
        let clock = ledger::now_ms();
        if let (Some(account), Some(p)) = (self.writers[i], state.players.get(&id)) {
            if let Some(world) = state.worlds.get(&p.world_id) {
                let step = (world, from, p.body);
                self.boiler.step_on(step, &p.world_id, account, clock);
            }
        }
        let hurt = terrain::hurt(state, id) || self.boiler.burns(state, id, clock);
        if hurt && !self.mood(i).proof {
            return self.respawn(state, i, id, tick);
        }
        // Direction, steps, jumps and punches are drawn from the state and the speeds.
        let mut shown = [0u8; 61];
        shown[..4].copy_from_slice(&wire[..4]);
        shown[8..12].copy_from_slice(&(id.get() as u32).to_le_bytes());
        for part in [16..20, 28..44, 48..56] {
            shown[part.clone()].copy_from_slice(&wire[part]);
        }
        Ok(shown.to_vec().into())
    }
}

/// Distance a player may still cover, in tiles. It grows with time up to a limit, so that
/// a short delay of the network is no reason to put anybody back.
#[derive(Clone, Copy, Default)]
struct Leash {
    left: f32,
    since: u64,
    /// Earliest step for telling the player again where they are.
    told: u64,
}
impl Leash {
    /// Tiles for each second. Running needs 8, falling more.
    const SPEED: f32 = 20.;
    const LONGEST: f32 = 8.;
    fn allows(&mut self, tick: u64, hz: u64, far: f32) -> bool {
        let steps = tick.saturating_sub(self.since) as f32;
        self.left = (self.left + steps * Self::SPEED / hz as f32).min(Self::LONGEST);
        self.since = tick;
        let allowed = far <= self.left;
        if allowed {
            self.left -= far;
        }
        allowed
    }
}

/// Movement is news for the others only. An echo would pull its own player back.
fn is_movement(packet: &[u8]) -> bool {
    packet.len() == 61 && packet.starts_with(&[4, 0, 0, 0, 0])
}

async fn pump(
    store: &Store,
    engine: &mut ComfortEngine,
    connections: &mut Connections,
    (child, ip): (&tokio::process::Child, std::net::Ipv4Addr),
    (mut input, mut output): (ChildStdout, ChildStdin),
    mut rx: mpsc::Receiver<Control>,
    research: &mut Option<research::Exporter>,
) -> Result<()> {
    let port = timeout(SILENCE, input.read_u16_le()).await??;
    if connections.native_logon.is_some() && std::env::var("KELP_QA_HANDOFF").as_deref() == Ok("1")
    {
        connections.redirect = Some(std::net::SocketAddrV4::new(ip, port));
    }
    if port == 0 {
        return Err("invalid UDP port".into());
    }
    helper::check(child).await?;
    println!("{{\"event\":\"ready\",\"port\":{port},\"address\":\"{ip}\"}}");
    let start = Instant::now();
    let step = 1000 / u64::from(engine.state().config.engine.tick_rate_hz.max(1));
    let mut tick = 0;
    let metrics = std::env::var("KELP_METRICS").as_deref() == Ok("1");
    let mut next_report = 60_000;
    let mut view = observers::View::default();
    let mut data = [0u8; 8196];
    let mut trace_budget = if std::env::var_os("KELP_QA_TRACE").is_some() {
        64
    } else {
        0
    };
    loop {
        let mut head = [0; 5];
        timeout(SILENCE, input.read_exact(&mut head)).await??;
        let [action, slot, channel, lo, hi] = head;
        let i = usize::from(slot);
        let n = usize::from(u16::from_le_bytes([lo, hi]));
        let expected = match action {
            1 => n == 4,
            3 => n <= data.len(),
            _ => n == 0,
        };
        if action > 3 || i >= LIMIT || channel != 0 || !expected {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        timeout(SILENCE, input.read_exact(&mut data[..n])).await??;
        let began = Instant::now();
        let mut changed = false;
        let mut logged_out = None;
        match rx.try_recv() {
            Ok(Control::Logout(id, login, reply)) => {
                connections.log_out(id, login);
                changed = true;
                logged_out = Some(reply);
            }
            Ok(Control::Login(verified, kept, reply)) if !reply.is_closed() => {
                changed = true;
                let _ = reply.send(connections.admit(verified, *kept, ledger::now_ms()));
            }
            _ => {}
        }
        let now = start.elapsed().as_millis() as u64;
        // Counted from the clock, so that waits measured in steps keep their length
        // when a step begins late.
        let due = now / step.max(1) + 1;
        let mut closed = 0u64;
        if changed || due > tick {
            for expired in connections.gate.expire(engine.state_mut()) {
                if let Some(index) = connections.peers.iter().position(|p| *p == Some(expired)) {
                    connections.forget(engine.state_mut(), index);
                    closed |= 1u64 << index;
                }
            }
        }
        if due > tick {
            let begun = Instant::now();
            engine.step_tick(now)?;
            engine.state_mut().events.clear();
            // The journal still has everything, so a failed save only delays.
            if connections.ledger.work(now).await.is_err() {
                eprintln!("qa autosave failed");
            }
            connections.market_step(engine.state_mut()).await;
            connections.purge_step(ledger::now_ms());
            connections.effects_step(engine.state(), ledger::now_ms());
            connections
                .steam_step(engine.state_mut(), ledger::now_ms())
                .await;
            connections.fishing_step(engine.state(), ledger::now_ms());
            connections
                .fights_step(engine.state_mut(), ledger::now_ms())
                .await;
            if tick % 20 == 0 {
                let now = ledger::now_ms();
                connections.events_step(engine.state(), now).await;
                connections.turn_skies(engine.state(), now).await;
                connections.end_access(now).await;
            }
            tick = due;
            for i in 0..LIMIT {
                if connections.menu_due[i] != 0 && connections.menu_due[i] <= tick {
                    match connections.arrive(engine.state(), i).await {
                        Ok(menu) => connections.hub.answer(i, menu),
                        Err(_) => eprintln!("qa menu could not be made slot={i}"),
                    }
                }
            }
            connections.gauges.step.note(begun.elapsed());
            if let Some(exporter) = research {
                let took = begun.elapsed().as_micros() as u64;
                exporter.tick(took, engine.state().players.len());
            }
            let pending = connections.unconfirmed.len()
                + connections.arrivals.len()
                + connections.questions.len()
                + connections.saving.len();
            connections.gauges.pending = connections.gauges.pending.max(pending);
            if metrics && now >= next_report {
                next_report = now + 60_000;
                eprintln!("qa metrics {}", connections.report(now / 1000));
            }
        }
        // Between steps as well, so that changes are written and shown soon.
        if connections.ledger.hurry(now).await.is_err() {
            eprintln!("qa autosave failed");
        }
        if let Some(mut backups) = connections.backups.take() {
            let clock = ledger::now_ms();
            backups.step(&connections.ledger, clock, false).await;
            connections.backups = Some(backups);
        }
        connections.confirm_edits(engine.state_mut()).await;
        connections.save_records(false).await;
        connections
            .confirm_personal(engine.state(), tick * step, false)
            .await;
        connections.arrivals_step(engine.state()).await;
        connections.answer_questions(engine.state_mut()).await;
        let awaiting_login = action == 3 && !connections.active[i];
        let native_stage =
            if action == 3 && connections.active[i] && connections.native_logon.is_some() {
                match crate::protocol::decode(0, &data[..n]) {
                    Ok(crate::protocol::Payload::Text(_, text))
                        if text.lines().any(|line| line == "action|enter_game") =>
                    {
                        Some("enter_game")
                    }
                    Ok(crate::protocol::Payload::Text(_, text))
                        if text.lines().any(|line| line == "action|refresh_item_data") =>
                    {
                        Some("refresh_item_data")
                    }
                    Ok(crate::protocol::Payload::Text(_, text))
                        if text.lines().any(|line| line == "action|join_request") =>
                    {
                        Some("join_request")
                    }
                    _ => None,
                }
            } else {
                None
            };
        let result = match connections.screen(engine.shield(), action, i, &data[..n], now) {
            Ok(()) => {
                connections
                    .dispatch(store, engine.state_mut(), action, i, &data[..n], tick)
                    .await
            }
            Err(err) => Err(err),
        };
        if let Some((account, point)) = connections.pending.take() {
            connections.save_personal(store, account, personal::Personal::Point(point));
        }
        if let Some(error) = result.as_ref().err().filter(|_| {
            // The reason and the size only. Packets can hold tickets.
            trace_budget > 0 && action == 3 && !awaiting_login
        }) {
            trace_budget -= 1;
            let (kind, why) = (error.kind(), error.message());
            eprintln!(
                "qa stage=authenticated_packet_rejected slot={i} bytes={n} kind={kind:?} why={why}"
            );
        }
        if let Some(stage) = native_stage.filter(|_| trace_budget > 0) {
            trace_budget -= 1;
            eprintln!("qa stage={stage} slot={i}");
        }
        if trace_budget > 0 && (action == 1 || action == 2 || awaiting_login) {
            trace_budget -= 1;
            let protocol = if awaiting_login {
                crate::protocol::login_fields(&data[..n])
                    .ok()
                    .map(|(version, _)| version)
            } else {
                None
            };
            eprintln!(
                "{}",
                match protocol {
                    Some(version) => format!(
                        "qa event={action} slot={i} protocol={version} accepted={}",
                        result.is_ok()
                    ),
                    None => format!("qa event={action} slot={i} accepted={}", result.is_ok()),
                }
            );
        }
        let failed = result.is_err();
        let response = match result {
            Ok(response) => response,
            Err(_) => {
                if awaiting_login {
                    connections.door.failed(i, now);
                }
                connections.forget(engine.state_mut(), i);
                closed |= 1u64 << i;
                Arc::from([])
            }
        };
        if let Some(exporter) = research {
            let state = engine.state();
            exporter.observe(connections, state, action, i, &data[..n], failed, closed);
            if action == 3 && response[..] == crate::logon::failed_entry()[..] {
                exporter.join_refused(i);
            }
        }
        let mut frames = if connections.native_logon.is_some() && (action != 0 || closed != 0) {
            view.update(connections, engine.state(), i, &response)
        } else {
            observers::Frames::default()
        };
        let response = match connections.native_spawned[i] && is_movement(&response) {
            true => Arc::from([]),
            false => response,
        };
        // A world that is stored by now, for a client that asked earlier.
        if frames.count <= MAX_BEFORE_ARRIVAL && response.is_empty() {
            if let Some((slot, wire)) = connections.next_arrival().await {
                let state = engine.state_mut();
                match connections
                    .dispatch(store, state, 3, slot, &wire, tick)
                    .await
                {
                    Ok(map) => {
                        frames.push_large(slot, &map);
                        frames.append(view.update(connections, engine.state(), slot, &map));
                    }
                    Err(_) => {
                        connections.forget(state, slot);
                        closed |= 1u64 << slot;
                    }
                }
            }
        }
        connections.greet_step(engine.state(), ledger::now_ms());
        connections.books_step(now);
        connections.announce_step(ledger::now_ms()).await;
        connections.hub.drain(&mut frames);
        let mut reply = [0u8; 12];
        reply[..8].copy_from_slice(&closed.to_le_bytes());
        reply[8..].copy_from_slice(&u32::try_from(response.len())?.to_le_bytes());
        if reply[11] != 0 {
            return Err("reply exceeds 24 bits".into());
        }
        reply[11] = frames.count;
        connections.pace.note(began.elapsed());
        connections.gauges.event.note(began.elapsed());
        timeout(SILENCE, async {
            output.write_all(&reply).await?;
            output.write_all(&response).await?;
            output.write_all(&frames.bytes).await
        })
        .await??;
        // Confirmed once the helper was told to close the connection.
        if let Some(reply) = logged_out {
            let _ = reply.send(());
        }
    }
}

/// Storage, terrain and dialogs have a single implementation, and rights in worlds are
/// always enforced. Their old switches are
/// accepted with the value that selected it, so that existing scripts keep working, and
/// refused with any other. Returns whether new worlds get additional terrain.
fn retired_switches(value: impl Fn(&str) -> Option<String>) -> Result<bool> {
    for name in ["KELP_QA_STORAGE", "KELP_QA_DIALOGS", "KELP_QA_PERMISSIONS"] {
        if value(name).is_some_and(|v| v != "toolkit") {
            return Err(format!("{name} no longer selects anything, remove it").into());
        }
    }
    match value("KELP_QA_TERRAIN").as_deref() {
        None | Some("toolkit") => Ok(false),
        Some("features") => Ok(true),
        Some(_) => Err("KELP_QA_TERRAIN accepts only features".into()),
    }
}

/// Verifies a local copy of a Nemo release against the items of this server. New
/// items are only counted, because clients have to know them first.
pub(crate) fn nemo_release(
    copy: &Path,
    pin: &crate::integrations::registry::ReleasePin,
) -> ComfortResult<String> {
    let release = crate::integrations::registry::Release::load(copy, pin)?;
    let live = ledger::basic_catalog()?;
    release.check_compatible(&live)?;
    Ok(format!(
        "qa nemo source={:?} items={} not_activated={}",
        release.source(),
        release.items().count(),
        release.unknown_to(&live).count()
    ))
}

/// For commands beside the server: what players own is known only with the item file.
pub(crate) fn know_items() -> ComfortResult<()> {
    let Some(path) = std::env::var_os("KELP_QA_ITEMS") else {
        return Ok(());
    };
    let file = crate::logon::load_catalog(Path::new(&path))
        .map_err(|e| ComfortError::config(format!("KELP_QA_ITEMS: {e}")))?;
    // Any other file is ignored here as it is by the server.
    if let Ok(read) = blocks::read(file.items()) {
        blocks::install(read.table);
    }
    Ok(())
}

pub async fn run(engine: &mut ComfortEngine, root: &Path, host: &Path) -> Result<()> {
    accounts::validate(root)?;
    // Starting without that database would look as if every account was gone.
    if std::env::var_os("KELP_PG_SOCKET").is_some() {
        return Err("KELP_PG_SOCKET: PostgreSQL is no longer supported".into());
    }
    // A local socket pair exposes this process's OS credentials without an FFI boundary.
    let (local, _remote) = UnixStream::pair()?;
    if local.peer_cred()?.uid() != std::fs::metadata(root)?.uid() {
        return Err("account directory must belong to the operator".into());
    }
    let protocol =
        std::env::var("KELP_QA_PROTOCOL").map_or(Ok(228), |value| value.parse::<u32>())?;
    let exposure = exposure::Exposure::read(|name| std::env::var(name).ok())?;
    exposure.verify()?;
    let local = exposure.tunnel.is_none();
    let limits = door::Limits::read(|name| std::env::var(name).ok(), local)?;
    let catalog = std::env::var_os("KELP_QA_ITEMS")
        .map(|path| crate::logon::load_catalog(Path::new(&path)))
        .transpose()?;
    let cdn = std::env::var_os("KELP_QA_CDN_HOST")
        .map(std::ffi::OsString::into_string)
        .transpose()
        .map_err(|_| "invalid CDN host")?;
    if let Some(host) = &cdn {
        if catalog.is_none()
            || host.len() > 253
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err("expected a CDN hostname and KELP_QA_ITEMS".into());
        }
    }
    let native_logon = catalog
        .as_ref()
        .map(|catalog| crate::logon::acceptance(protocol, catalog.checksum, cdn.as_deref()).into());
    let more_terrain = retired_switches(|name| std::env::var(name).ok())?;
    let on = |name: &str| std::env::var(name).as_deref() == Ok("toolkit");
    let features = hub::Features {
        social: on("KELP_QA_SOCIAL"),
        market: on("KELP_QA_MARKET"),
    };
    if let Some(copy) = std::env::var_os("KELP_QA_NEMO_COPY") {
        let pin = crate::integrations::registry::ReleasePin::new(
            &std::env::var("KELP_QA_NEMO_RELEASE")?,
            &std::env::var("KELP_QA_NEMO_KEY")?,
        )?;
        eprintln!("{}", nemo_release(Path::new(&copy), &pin)?);
    }
    if let Ok(seconds) = std::env::var("KELP_QA_WORM_DAY") {
        worms::set_day(&seconds)?;
    }
    if let Ok(seconds) = std::env::var("KELP_QA_LOCK_HOUR") {
        locks::set_hour(&seconds)?;
    }
    if let Ok(gems) = std::env::var("KELP_QA_ALLOWANCE") {
        ledger::set_allowance(&gems)?;
    }
    let blocks = on("KELP_QA_BLOCKS");
    let mut facts = blocks::Facts::default();
    if blocks {
        // New items of a release are not activated, so these would contradict it.
        if std::env::var_os("KELP_QA_NEMO_COPY").is_some() {
            return Err("KELP_QA_BLOCKS cannot be used with a Nemo release".into());
        }
        let file = catalog
            .as_ref()
            .ok_or("KELP_QA_BLOCKS needs KELP_QA_ITEMS")?;
        facts = blocks::read(file.items())?;
        blocks::install(std::mem::take(&mut facts.table));
        let (all, clothes) = (blocks::all().len(), blocks::clothes().len());
        let recipes = mixing::known();
        eprintln!("qa items blocks={all} clothes={clothes} mixtures={recipes}");
    }
    // What players own already stays known when nothing more is sold.
    if let Some(Ok(read)) = catalog
        .as_ref()
        .filter(|_| !blocks)
        .map(|f| blocks::read(f.items()))
    {
        blocks::install(read.table);
    }
    let options = ledger::Options {
        blocks,
        market: features.market,
        features: more_terrain,
        // Scenarios that only need something to build with buy it from the small store.
        original: std::env::var("KELP_QA_STORE").as_deref() != Ok("supply"),
    };
    let backups = ledger::backups::Backups::from_env(root)?;
    let ledger = ledger::Ledger::open(root, options).await?;
    let remembered = match std::env::var("KELP_QA_NATIVE_RESUME").as_deref() {
        Ok("1") if native_logon.is_some() => Some(Remembered::new(Sessions::new(LIMIT)?.into())),
        Ok("1") => return Err("KELP_QA_NATIVE_RESUME needs KELP_QA_ITEMS".into()),
        _ => None,
    };
    let mut connections = Connections {
        gate: Admission::new(LIMIT, protocol)?,
        peers: [None; LIMIT],
        active: [false; LIMIT],
        last: [None; LIMIT],
        respawn_after: [0; LIMIT],
        tick: 0,
        journeys: Default::default(),
        native_logon,
        catalog: catalog.map(|catalog| catalog.packet),
        catalog_sent: [false; LIMIT],
        books: [None; LIMIT],
        native_spawned: [false; LIMIT],
        names: VecDeque::new(),
        pace: Pace::default(),
        gauges: gauge::Gauges::default(),
        strides: [Stride::default(); LIMIT],
        leashes: [Leash::default(); LIMIT],
        points: std::array::from_fn(|_| None),
        touched: std::array::from_fn(|_| None),
        save_after: [0; LIMIT],
        pending: None,
        saving: Vec::new(),
        backups,
        arrivals: Vec::new(),
        accounts: [None; LIMIT],
        styles: std::array::from_fn(|_| dialogs::Style::default()),
        entering: Vec::new(),
        attachments: Attachments::new(),
        sky: Default::default(),
        skies: Default::default(),
        objects: Objects::default(),
        grounds: ground::Grounds::default(),
        dialogs: std::array::from_fn(|_| dialogs::Editor::default()),
        cards: cards::Cards::default(),
        hub: hub::Hub::new(features)?,
        ledger,
        questions: Vec::new(),
        lookups: Arc::new(Semaphore::new(questions::LOOKUPS)),
        unconfirmed: Vec::new(),
        boiler: Default::default(),
        shops: [shop::Shop::default(); LIMIT],
        writers: [None; LIMIT],
        tool_after: [0; LIMIT],
        cracks: cracks::Cracks::new(facts.tough),
        farm: farm::Farm::new(facts.seeds).with(facts.providers),
        menu_due: [0; LIMIT],
        since: [None; LIMIT],
        worn: std::array::from_fn(|_| Default::default()),
        personas: std::array::from_fn(|_| Default::default()),
        directory: Directory::default(),
        redirect: None,
        door: door::Door::new(limits, local),
        tunnel: !local,
        remembered,
        native_names: std::array::from_fn(|_| None),
    };
    for (id, owner) in connections.ledger.owners().await {
        if let Some(land) = connections.ledger.land(&id).await {
            connections.directory.set_listed(&id, land.settings.listed);
        }
        connections.directory.entered(id, owner);
    }
    connections.hub.load(&connections.ledger).await?;
    if features.any() {
        eprintln!("qa {features:?}");
    }
    let mut research = research::Exporter::from_env()?;
    let store = Store(connections.ledger.records());
    let browsers = match std::env::var("KELP_QA_REMEMBER_DAYS") {
        Err(_) => browsers::Browsers::new(browsers::SHORT),
        Ok(days) => {
            let days = days.parse::<u64>().ok().filter(|d| (1..=90).contains(d));
            let days = days.ok_or("KELP_QA_REMEMBER_DAYS has to be 1 to 90")?;
            browsers::Browsers::restore(store.logins().await?.as_deref(), days * browsers::DAY)?
        }
    };
    connections.hub.packs = events::packs()?;
    connections.hub.codes = codes::Codes::from_env()?;
    connections.hub.community = codes::community()?;
    if let Some(names) = std::env::var_os("KELP_QA_OPERATORS") {
        let names = names.into_string().map_err(|_| "invalid operator name")?;
        for name in names.split(',') {
            // An unused name could be registered by anyone later.
            let (id, _) = store
                .find(name)
                .await?
                .ok_or("operators need an existing account")?;
            connections.hub.add_operator(id)?;
        }
    }
    let path = root.join("control.sock");
    let listener = helper::bind_control(&path)?;
    let bound = std::fs::symlink_metadata(&path)?;
    let result = async {
        let host = host.canonicalize()?;
        let mut command = helper::command(root, &host)?;
        command.args(exposure.arguments());
        let mut child = command
            .env_clear()
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (tx, rx) = mpsc::channel(1);
        let input = child.stdout.take().ok_or("child stdout")?;
        let output = child.stdin.take().ok_or("child stdin")?;
        engine.start()?;
        let started = Instant::now();
        let desk = Desk {
            store: &store,
            tx,
            worker: Arc::new(Semaphore::new(1)),
            browsers,
            remembered: connections.remembered.clone(),
            unconfirmed: false,
        };
        let status = tokio::select! {
            result=pump(&store,engine,&mut connections,(&child, *exposure.address.ip()),(input,output),rx,&mut research)=>result,
            result=control(listener,desk)=>result,
            result=helper::stop_requested()=>result,
        };
        let seconds = started.elapsed().as_secs();
        eprintln!("qa metrics {}", connections.report(seconds));
        for i in 0..LIMIT {
            connections.forget(engine.state_mut(), i);
        }
        if let Some(exporter) = research.take() {
            exporter.finish(&connections, engine.state());
        }
        connections.confirm_personal(engine.state(), 0, true).await;
        connections.save_records(true).await;
        if let Some(mut backups) = connections.backups.take() {
            backups.step(&connections.ledger, 0, true).await;
        }
        let Connections {
            ledger, pace, hub, ..
        } = connections;
        ledger.shut().await?;
        eprintln!("qa {pace:?}");
        if features.any() {
            eprintln!("qa {:?}", hub.counts);
        }
        if std::env::var_os("KELP_QA_SHIELD_METRICS").is_some() {
            let (shield, sessions) = engine.shield().snapshot_with_session_metrics();
            eprintln!(
                "qa shield admitted={} rejected_ip={} rejected_subnet={} rejected_global={} rejected_session={}",
                shield.admitted_total,
                shield.dropped_ip_rate,
                shield.dropped_subnet_rate,
                shield.dropped_pre_auth_shed,
                sessions.dropped_session_rate,
            );
        }
        let stopped = engine.shutdown();
        if timeout(Duration::from_secs(1), child.wait()).await.is_err() {
            child.kill().await?;
        }
        stopped?;
        status
    }
    .await;
    if let Ok(now) = std::fs::symlink_metadata(&path) {
        if (now.dev(), now.ino()) == (bound.dev(), bound.ino()) {
            std::fs::remove_file(path)?;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk(store: &Store, tx: mpsc::Sender<Control>) -> Result<Desk<'_>> {
        Ok(Desk {
            store,
            tx,
            worker: Arc::new(Semaphore::new(1)),
            browsers: browsers::Browsers::new(browsers::SHORT),
            remembered: Some(Remembered::new(Sessions::new(LIMIT)?.into())),
            unconfirmed: false,
        })
    }
    async fn request(socket: &mut UnixStream, desk: &mut Desk<'_>) -> Result<()> {
        let request = read_request(socket).await?;
        answer(socket, request, desk).await
    }

    pub(super) async fn connections() -> Result<Connections> {
        Ok(Connections {
            gate: Admission::new(LIMIT, 228)?,
            peers: [None; LIMIT],
            active: [false; LIMIT],
            last: [None; LIMIT],
            respawn_after: [0; LIMIT],
            tick: 0,
            journeys: Default::default(),
            native_logon: None,
            catalog: None,
            catalog_sent: [false; LIMIT],
            books: [None; LIMIT],
            native_spawned: [false; LIMIT],
            names: VecDeque::new(),
            pace: Pace::default(),
            gauges: gauge::Gauges::default(),
            strides: [Stride::default(); LIMIT],
            leashes: [Leash::default(); LIMIT],
            points: std::array::from_fn(|_| None),
            touched: std::array::from_fn(|_| None),
            save_after: [0; LIMIT],
            pending: None,
            saving: Vec::new(),
            backups: None,
            arrivals: Vec::new(),
            accounts: [None; LIMIT],
            styles: std::array::from_fn(|_| dialogs::Style::default()),
            entering: Vec::new(),
            attachments: Attachments::new(),
            sky: Default::default(),
            skies: Default::default(),
            objects: Objects::default(),
            grounds: ground::Grounds::default(),
            dialogs: std::array::from_fn(|_| dialogs::Editor::default()),
            cards: cards::Cards::default(),
            hub: hub::Hub::new(hub::Features::default())?,
            ledger: ledger::Ledger::unreliable(ledger::Options::default()).await?,
            questions: Vec::new(),
            lookups: Arc::new(Semaphore::new(questions::LOOKUPS)),
            unconfirmed: Vec::new(),
            boiler: Default::default(),
            shops: [shop::Shop::default(); LIMIT],
            writers: [None; LIMIT],
            tool_after: [0; LIMIT],
            cracks: cracks::Cracks::default(),
            farm: farm::Farm::new(Default::default()),
            menu_due: [0; LIMIT],
            since: [None; LIMIT],
            worn: std::array::from_fn(|_| Default::default()),
            personas: std::array::from_fn(|_| Default::default()),
            directory: Directory::default(),
            redirect: None,
            door: door::Door::new(door::Limits::read(|_| None, true)?, true),
            tunnel: false,
            remembered: None,
            native_names: std::array::from_fn(|_| None),
        })
    }

    #[tokio::test]
    async fn research_records_causes_without_identity() -> Result<()> {
        let dir = std::env::temp_dir().canonicalize()?.join(format!(
            "kelp-research-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&dir)?;
        assert!(research::Exporter::open(&dir, "real").is_err());
        assert!(research::Exporter::open(Path::new("relative"), "live").is_err());
        let mut exporter = research::Exporter::open(&dir, "simulation")?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        generated::landing(state, &WorldId::parse("COVE42")?, false)?;
        let mut slots = connections().await?;
        slots.native_logon = Some(crate::logon::acceptance(228, 0, None).into());
        let id = AccountId::new(987_654_321).unwrap();
        let token = slots
            .admit(Verified(id, "HiddenName".into()), Default::default(), 0)
            .unwrap();
        let mut login = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        login.extend(token.expose_bytes());
        let text = |t: &str| [b"\x02\0\0\0", t.as_bytes()].concat();
        let steps = [
            (1, vec![], false),
            (3, login, false),
            (3, text("action|join_request\nname|HiddenName!"), true),
            (3, text("action|join_request\nname|COVE42"), false),
            (3, text("action|quit_to_exit"), false),
            (3, text("action|join_request\nname|COVE42"), false),
            (2, vec![], false),
        ];
        for (tick, (action, wire, refused)) in steps.into_iter().enumerate() {
            slots.event(state, action, 0, &wire, tick as u64)?;
            exporter.observe(&slots, state, action, 0, &wire, false, 0);
            if refused {
                exporter.join_refused(0);
            }
        }
        exporter.finish(&slots, state);
        let file = std::fs::read_dir(&dir)?.next().ok_or("no file")??.path();
        let written = std::fs::read_to_string(file)?;
        std::fs::remove_dir_all(&dir)?;
        for secret in [
            "HiddenName",
            "987654321",
            std::str::from_utf8(token.expose_bytes())?,
        ] {
            assert!(!written.contains(secret));
        }
        let kinds: Vec<&str> = written
            .lines()
            .skip(1)
            .map(|line| {
                let kind = line.split("\"type\":\"").nth(1).unwrap();
                kind.split('"').next().unwrap()
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "session_phase", // 1 connected
                "session_phase", // 2 authenticated
                "dialog_choice", // 3 join
                "condition",     // 4 refused
                "dialog_choice", // 5 join
                "world_snapshot",
                "world_enter",
                "inventory_snapshot",
                "property",
                "session_phase", // 10 exit requested
                "world_leave",
                "dialog_choice", // 12 join
                "world_enter",
                "inventory_snapshot",
                "property",
                "session_phase", // 16 disconnected
                "world_leave",
            ]
        );
        for (line, cause) in [(2, 1), (4, 3), (7, 5), (11, 10), (13, 12), (17, 16)] {
            let line = written.lines().nth(line).unwrap();
            assert!(line.contains(&format!("\"cause\":{cause},")), "{line}");
        }
        Ok(())
    }

    /// A live listener with one player in a world of their own. Returns the
    /// engine and the slots, with the player already standing in the map.
    async fn playing_one() -> Result<(ComfortEngine, Connections, usize, PlayerId)> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let mut slots = connections().await?;
        slots.native_logon = Some(crate::logon::acceptance(228, 0, None).into());
        let id = AccountId::new(1).unwrap();
        let name = "tester".to_string();
        let token = slots.gate.local_ticket(Verified(id, name.clone()))?;
        slots.names.push_back(Known {
            unread: 0,
            id,
            name: name.clone(),
            point: None,
            style: dialogs::Style::default(),
            persona: Default::default(),
            login: 0,
        });
        slots.event(state, 1, 0, &[], 0)?;
        let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend(token.expose_bytes());
        slots.event(state, 3, 0, &wire, 0)?;
        let world = WorldId::parse("REEF")?;
        slots.ledger.enter(state, &world, None).await?;
        let join = format!("\x02\0\0\0action|join_request\nname|{world}");
        let store = Store(slots.ledger.records());
        slots
            .dispatch(&store, state, 3, 0, join.as_bytes(), 1)
            .await?;
        assert!(slots.native_spawned[0]);
        let player = slots
            .gate
            .player_id(slots.peers[0].unwrap())
            .ok_or("no player")?;
        Ok((engine, slots, 0, player))
    }

    #[tokio::test]
    async fn a_player_never_edits_far_away_or_faster_than_its_leash() -> Result<()> {
        let (mut engine, mut slots, slot, player) = playing_one().await?;
        let state = engine.state_mut();
        let body = state.players[&player].body;
        let (x, y) = (body.x, body.y);
        // The tool packet: kind 4 word, then a 56 byte header with the kind of
        // use at byte 0, the tool at 20 and the tile at 44 and 48.
        let tool = |tx: u32, ty: u32| {
            let mut h = [0u8; 56];
            h[0] = 3;
            for (offset, v) in [(20usize, 18u32), (44, tx), (48, ty)] {
                h[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            [b"\x04\0\0\0".as_slice(), &h].concat()
        };
        let here = (x.floor() as u32, y.floor() as u32);
        let world = WorldId::parse("REEF")?;
        let store = Store(slots.ledger.records());
        // Far away: the edit is refused and nothing changes.
        let (far_x, far_y) = (here.0 + 10, here.1);
        let before = state.worlds[&world].get_tile(far_x, far_y);
        let far = tool(far_x, far_y);
        let answer = slots.dispatch(&store, state, 3, slot, &far, 10).await?;
        assert!(String::from_utf8_lossy(&answer).contains("Out of reach"));
        let after = state.worlds[&world].get_tile(far_x, far_y);
        assert_eq!(before, after);
        let near = tool(here.0, here.1 + 1);
        let first = slots.dispatch(&store, state, 3, slot, &near, 12).await?;
        assert!(first.is_empty(), "the near edit answered: {first:?}");
        // Twice on the same tick: the second is dropped, not queued. The first
        // one sets `tool_after` for the next ticks, so nothing runs until then.
        let again = slots.dispatch(&store, state, 3, slot, &near, 12).await?;
        assert!(again.is_empty(), "a second edit on one tick ran: {again:?}");
        // One tick is not enough: the gap is a whole number of ticks.
        let next = slots.dispatch(&store, state, 3, slot, &near, 12).await?;
        assert!(next.is_empty(), "an edit one tick later ran: {next:?}");
        Ok(())
    }

    /// The same wire a player uses to act on a tile.
    fn tool_frame(x: u32, y: u32) -> Vec<u8> {
        let mut h = [0u8; 56];
        h[0] = 3;
        for (offset, v) in [(20usize, 18u32), (44, x), (48, y)] {
            h[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
        }
        [b"\x04\0\0\0".as_slice(), &h].concat()
    }

    #[tokio::test]
    async fn tapping_forbidden_tiles_thirty_times_is_recorded_and_still_playable() -> Result<()> {
        let (mut engine, mut slots, slot, player) = playing_one().await?;
        let state = engine.state_mut();
        let body = state.players[&player].body;
        let (far_x, far_y) = (body.x.floor() as u32 + 10, body.y.floor() as u32);
        let store = Store(slots.ledger.records());
        let account = AccountId::new(1).unwrap();
        let now = 1_000;
        for step in 0..30u64 {
            let answer = slots
                .dispatch(
                    &store,
                    state,
                    3,
                    slot,
                    &tool_frame(far_x, far_y),
                    now + step * 10,
                )
                .await?;
            assert!(
                String::from_utf8_lossy(&answer).contains("Out of reach"),
                "the far tap answered: {}",
                String::from_utf8_lossy(&answer)
            );
        }
        let found: Vec<_> = slots
            .hub
            .guard
            .evidence()
            .iter()
            .filter(|e| e.account == account && e.rule == crate::security::Rule::Reach)
            .collect();
        assert_eq!(found.len(), 30, "every far tap is on record");
        assert!(
            found.iter().all(|e| !e.enforced),
            "observe mode never stops"
        );
        assert!(slots.hub.guard.score(account, now + 290) > 0);
        // The same player may still act on a tile right next to them.
        let (near_x, near_y) = (body.x.floor() as u32, body.y.floor() as u32 + 1);
        let answer = slots
            .dispatch(
                &store,
                state,
                3,
                slot,
                &tool_frame(near_x, near_y),
                now + 320,
            )
            .await?;
        assert!(
            !String::from_utf8_lossy(&answer).contains("Out of reach"),
            "an honest action was refused"
        );
        Ok(())
    }

    #[tokio::test]
    async fn honest_building_two_hundred_blocks_keeps_the_score_at_zero() -> Result<()> {
        let (mut engine, mut slots, slot, player) = playing_one().await?;
        let state = engine.state_mut();
        let body = state.players[&player].body;
        let (x0, y0) = (body.x.floor() as u32, body.y.floor() as u32 + 1);
        let account = AccountId::new(1).unwrap();
        let store = Store(slots.ledger.records());
        let dirt = ItemId::new(2).unwrap();
        state
            .players
            .get_mut(&player)
            .unwrap()
            .inventory
            .try_add(&state.items, dirt, 200)?;
        let mut placed = 0;
        for step in 0..200u64 {
            let x = x0 + (step as u32 % 4);
            let y = y0 + (step as u32 / 4) % 8;
            let mut h = [0u8; 56];
            h[0] = 3;
            for (offset, v) in [(20usize, 2u32), (44, x), (48, y)] {
                h[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            let frame = [b"\x04\0\0\0".as_slice(), &h].concat();
            // The player walks to the tile before placing it.
            let walked = state.players.get_mut(&player).unwrap();
            walked.body.x = x as f32 - 0.5;
            walked.body.y = y as f32 + 0.5;
            let answer = slots
                .dispatch(&store, state, 3, slot, &frame, 1_000 + step)
                .await?;
            let answer = String::from_utf8_lossy(&answer);
            assert!(!answer.contains("Out of reach"), "{step}: {answer}");
            placed += 1;
        }
        assert_eq!(
            slots.hub.guard.score(account, 1_000 + placed),
            0,
            "an honest builder is flagged"
        );
        Ok(())
    }

    #[test]
    fn a_leash_forgives_delays_but_no_teleports() {
        let mut leash = Leash::default();
        // Running for a minute, at 20 steps a second.
        assert!((1..=1200).all(|tick| leash.allows(tick, 20, 0.4)));
        // Two seconds without a packet, then the distance of half a second at once.
        assert!(leash.allows(1240, 20, 8.));
        assert!(!leash.allows(1240, 20, 0.1));
        // A long silence allows no more than a short one.
        assert!(!leash.allows(9000, 20, 8.1));
        assert!(leash.allows(9000, 20, 7.9));
        // Never faster than the limit for long.
        let mut leash = Leash::default();
        let far: f32 = (1..=2000)
            .filter(|&tick| leash.allows(tick, 20, 1.3))
            .map(|_| 1.3)
            .sum();
        assert!(far <= Leash::SPEED * 100. + Leash::LONGEST, "{far}");
    }

    #[tokio::test]
    async fn nobody_is_faster_than_a_tile_per_step_however_much_is_sent() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let hz = u64::from(engine.state().config.engine.tick_rate_hz);
        let mut slots = connections().await?;
        let verified = Verified(AccountId::new(1).unwrap(), "Test".into());
        let ticket = slots.admit(verified, Default::default(), 0).unwrap();
        let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend(ticket.expose_bytes());
        slots.event(engine.state_mut(), 1, 0, &[], 0)?;
        slots.event(engine.state_mut(), 3, 0, &wire, 0)?;
        let place = |engine: &ComfortEngine| {
            let body = engine.state().players.values().next().unwrap().body;
            (body.x, body.y)
        };
        let to = |x: f32, y: f32| {
            let mut move_ = [0u8; 61];
            move_[0] = 4;
            move_[28..32].copy_from_slice(&(x * 32.).to_le_bytes());
            move_[32..36].copy_from_slice(&(y * 32.).to_le_bytes());
            move_
        };
        let start = place(&engine);
        // Ten samples in every step for two seconds, each as far as one may go.
        for tick in 1..=2 * hz {
            engine.step_tick(tick * 1000 / hz)?;
            for _ in 0..10 {
                let (x, y) = place(&engine);
                // Too far, or too much for this step, is refused or ignored.
                let _ = slots.event(engine.state_mut(), 3, 0, &to(x + 0.9, y), tick);
            }
            let gone = place(&engine).0 - start.0;
            assert!(gone <= tick as f32, "{gone} tiles after {tick} steps");
        }
        let gone = place(&engine).0 - start.0;
        assert!(gone > hz as f32, "moves at all: {gone}");
        assert!(slots.pace.across > 0.8 * hz as f32 && slots.pace.across <= hz as f32);
        // Silence does not save up distance for later.
        let later = 100 * hz;
        engine.step_tick(later * 1000 / hz)?;
        let (x, y) = place(&engine);
        assert!(slots
            .event(engine.state_mut(), 3, 0, &to(x + 1.5, y), later)
            .is_err());
        assert_eq!(place(&engine), (x, y));
        Ok(())
    }

    #[test]
    fn retired_switches_cannot_ask_for_what_is_gone() {
        let with = |name: &'static str, value: &'static str| {
            retired_switches(move |n| (n == name).then(|| value.into())).ok()
        };
        assert_eq!(retired_switches(|_| None).ok(), Some(false));
        for name in [
            "KELP_QA_STORAGE",
            "KELP_QA_DIALOGS",
            "KELP_QA_PERMISSIONS",
            "KELP_QA_TERRAIN",
        ] {
            assert_eq!(with(name, "toolkit"), Some(false));
            assert_eq!(with(name, "classic"), None);
        }
        assert_eq!(with("KELP_QA_TERRAIN", "features"), Some(true));
        assert_eq!(with("KELP_QA_STORAGE", "features"), None);
    }

    #[tokio::test]
    async fn shield_rejects_bursts_but_allows_cleanup() -> Result<()> {
        let engine = ComfortEngine::new(ComfortConfig::default())?;
        let mut slots = connections().await?;
        let shield = engine.shield();
        // Without an address, and with one that is not complete.
        assert!(slots.screen(shield, 3, 0, &[], 0).is_err());
        assert!(slots.screen(shield, 1, 0, &[127, 0, 0], 0).is_err());
        slots.screen(shield, 1, 0, &[127, 0, 0, 1], 0)?;
        assert!((0..10_000).any(|_| slots.screen(shield, 3, 0, &[], 0).is_err()));
        slots.peers[0] = Some(slots.gate.connect(0)?);
        slots.active[0] = true;
        slots.screen(shield, 3, 0, &[], 0)?;
        assert!((0..10_000).any(|_| slots.screen(shield, 3, 0, &[], 0).is_err()));
        slots.screen(shield, 2, 0, &[], 0)?;
        Ok(())
    }

    #[tokio::test]
    async fn world_visibility() -> Result<()> {
        visibility(["KELP", "REEF", "START"]).await?;
        visibility(["Cove42", "REEF", "COVE42"]).await
    }

    async fn visibility(worlds: [&str; 3]) -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let mut slots = connections().await?;
        slots.native_logon = Some(crate::logon::acceptance(228, 0, None).into());
        let mut view = observers::View::default();
        for (i, world) in worlds.into_iter().enumerate() {
            let id = AccountId::new(i as u64 + 1).unwrap();
            let name = format!("test{i}");
            let token = slots.gate.local_ticket(Verified(id, name.clone()))?;
            slots.names.push_back(Known {
                unread: 0,
                id,
                name,
                point: None,
                style: dialogs::Style::default(),
                persona: Default::default(),
                login: 0,
            });
            slots.event(state, 1, i, &[], 0)?;
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(token.expose_bytes());
            let accepted = slots.event(state, 3, i, &wire, 0)?;
            let identity = crate::logon::account_identity(&format!("test{i}"), "");
            let menu = slots.world_page(state, i, id, Page::Home);
            let asked = slots.where_to();
            assert_eq!(
                &*accepted,
                crate::logon::ordered_packets(&[
                    &crate::logon::with_book(
                        &crate::logon::acceptance(228, 0, None),
                        crate::logon::checksum(b""),
                    ),
                    &identity,
                    &crate::logon::account_secured(),
                ])
            );
            let entered =
                slots.event(state, 3, i, b"\x02\0\0\0action|enter_game\nname|spoof", 0)?;
            assert_eq!(
                &*entered,
                crate::logon::ordered_packets(&[&identity, &menu, &asked])
            );
            assert!(!slots.native_spawned[i]);
            let mut join = b"\x02\0\0\0action|join_request\nname|".to_vec();
            join.extend(world.as_bytes());
            // `dispatch` does this before.
            let id = destination(&format!("action|join_request\nname|{world}")).unwrap();
            slots.ledger.enter(state, &id, None).await?;
            let response = slots.event(state, 3, i, &join, 1)?;
            let frames = view.update(&slots, state, i, &response);
            // Two avatars, each with everything about its look.
            assert_eq!(frames.count, if i == 2 { 12 } else { 0 });
            let mut bytes = frames.bytes.as_slice();
            while !bytes.is_empty() {
                let recipients = u64::from_le_bytes(bytes[..8].try_into()?);
                assert!(matches!(recipients, 1 | 4));
                let len = u16::from_le_bytes(bytes[8..10].try_into()?) as usize;
                bytes = &bytes[10 + len..];
            }
        }
        if worlds[0] == "Cove42" {
            let owner = AccountId::new(1).unwrap();
            let visitor = AccountId::new(3).unwrap();
            let busy = slots
                .directory
                .menu(state, visitor, Page::Busy, Menu::default());
            let busy = String::from_utf8_lossy(&busy);
            assert!(
                busy.find("add_floater|COVE42|2|").unwrap()
                    < busy.find("add_floater|REEF|1|").unwrap()
            );
            assert!(!String::from_utf8_lossy(&slots.directory.menu(
                state,
                visitor,
                Page::Mine,
                Menu::default()
            ))
            .contains("COVE42"));
            assert!(String::from_utf8_lossy(&slots.directory.menu(
                state,
                owner,
                Page::Mine,
                Menu::default()
            ))
            .contains("add_floater|COVE42|2|0.45|1185555199"));
        }
        let respawn = b"\x02\0\0\0action|respawn";
        let position = slots.event(state, 3, 0, respawn, 2)?;
        assert_eq!(position.get(67..75), Some(b"OnSetPos".as_slice()));
        let sent = view.update(&slots, state, 0, &position);
        assert_eq!(sent.count, 1);
        assert_eq!(&sent.bytes[..8], &4u64.to_le_bytes());
        assert!(slots.event(state, 3, 0, respawn, 3)?.is_empty());
        let mut forged = [0u8; 61];
        forged[0] = 4;
        forged[4] = 7;
        forged[48..56].fill(255);
        assert!(slots.event(state, 3, 0, &forged, 3)?.is_empty());
        assert!(slots.native_spawned[0]);
        let mut movement = [0; 61];
        movement[0] = 4;
        let frames = view.update(&slots, state, 0, &movement);
        assert_eq!(frames.count, 1);
        assert_eq!(&frames.bytes[..8], &4u64.to_le_bytes());
        assert_eq!(view.update(&slots, state, 1, &movement).count, 0);
        slots.event(state, 3, 0, b"\x02\0\0\0action|quit_to_exit", 2)?;
        let frames = view.update(&slots, state, 0, &[]);
        assert_eq!(frames.count, 1);
        assert_eq!(&frames.bytes[..8], &4u64.to_le_bytes());
        assert_eq!(state.players.len(), 2);
        if worlds[0] == "Cove42" {
            let mine = slots.event(
                state,
                3,
                0,
                b"\x02\0\0\0action|world_button\nbuttonClicked|w3_",
                3,
            )?;
            assert!(String::from_utf8_lossy(&mine).contains("add_floater|COVE42|1|0.45|1185555199"));
            let before = state.worlds.len();
            for name in [
                "",
                "A-B",
                "123_456",
                "a.b",
                " A",
                "A ",
                "a|b",
                "á",
                "🪸",
                "A/B",
                "A#1",
                "A\nname|B",
                "1234567890123456789012345",
            ] {
                let join = format!("\x02\0\0\0action|join_request\nname|{name}");
                let denied = slots.event(state, 3, 0, join.as_bytes(), 4)?;
                assert_eq!(&*denied, crate::logon::failed_entry());
                assert_eq!(state.worlds.len(), before);
                assert!(!slots.native_spawned[0]);
            }
        }
        Ok(())
    }

    /// Nemo on one side and the game on the other, without sockets for players.
    struct House<'a> {
        desk: Desk<'a>,
        rx: mpsc::Receiver<Control>,
        slots: Connections,
        engine: ComfortEngine,
    }
    impl House<'_> {
        /// One request as Nemo sends it, and the bytes that come back.
        async fn call(&mut self, op: u8, name: &str, secret: &[u8]) -> Result<Vec<u8>> {
            let (mut nemo, kelp) = UnixStream::pair()?;
            let mut frame = vec![0xff, 1, op, name.len() as u8, secret.len() as u8];
            frame.extend(name.bytes().chain(secret.iter().copied()));
            nemo.write_all(&frame).await?;
            let (request, socket) = {
                let mut kelp = kelp;
                (read_request(&mut kelp).await?, kelp)
            };
            let served = serve(socket, request, &mut self.desk, Duration::from_secs(20));
            tokio::pin!(served);
            loop {
                tokio::select! {
                    () = &mut served => break,
                    Some(message) = self.rx.recv() => match message {
                        Control::Login(verified, kept, reply) => {
                            let _ = reply.send(self.slots.admit(verified, *kept, 1));
                        }
                        Control::Logout(id, login, reply) => {
                            self.slots.log_out(id, login);
                            let _ = reply.send(());
                        }
                    },
                }
            }
            let mut answer = Vec::new();
            nemo.read_to_end(&mut answer).await?;
            Ok(answer)
        }
        /// Ticket and browser token of an answer.
        fn split(answer: &[u8]) -> (Vec<u8>, Vec<u8>) {
            let n = usize::from(answer[0]);
            assert!(n > 1, "refused");
            (answer[1..=n].to_vec(), answer[n + 2..].to_vec())
        }
        /// Connects with a ticket and tells whether that worked.
        fn play(&mut self, slot: usize, ticket: &[u8]) -> bool {
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(ticket);
            let state = self.engine.state_mut();
            self.slots.forget(state, slot);
            self.slots.event(state, 1, slot, &[], 0).unwrap();
            self.slots.event(state, 3, slot, &wire, 0).is_ok()
        }
        fn plays(&self, slot: usize) -> bool {
            let peer = self.slots.peers[slot];
            peer.is_some_and(|p| {
                let gate = &self.slots.gate;
                gate.authorize(p, Permission::GameplayConnect).is_ok()
            })
        }
    }

    #[tokio::test]
    async fn logins_and_logouts_end_exactly_what_they_should() -> Result<()> {
        const PASSWORD: &[u8] = b"synthetic passphrase";
        let mut slots = connections().await?;
        let (store, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let (tx, rx) = mpsc::channel(1);
        let desk = desk(&store, tx)?;
        slots.remembered = desk.remembered.clone();
        let engine = ComfortEngine::new(ComfortConfig::default())?;
        let mut h = House {
            desk,
            rx,
            slots,
            engine,
        };
        // The ticket works once. The browser may ask for another one, also once.
        let (ticket, browser) = House::split(&h.call(3, "Player", PASSWORD).await?);
        assert!(h.play(0, &ticket) && !h.play(1, &ticket));
        let (ticket, second) = House::split(&h.call(4, "", &browser).await?);
        assert_eq!(h.call(4, "", &browser).await?, [0]);
        assert!(!h.plays(0) && h.play(0, &ticket));

        // Long after the token has ended, its logout still reaches the game.
        h.desk.browsers.pass(60);
        assert_eq!(h.call(4, "", &second).await?, [0]);
        assert!(h.plays(0));
        assert_eq!(h.call(5, "", &second).await?, [1]);
        assert!(!h.plays(0));
        assert_eq!(h.call(5, "", &second).await?, [0], "nothing left to end");

        // The logout of an earlier browser leaves a newer login alone, and so does
        // one that was accepted before the newer login and is handled after it.
        let (_, old) = House::split(&h.call(3, "Player", PASSWORD).await?);
        let (accepted, number) = h.desk.browsers.ending(&SecretValue::new(old.clone()))?;
        let (ticket, new) = House::split(&h.call(3, "Player", PASSWORD).await?);
        assert!(h.play(0, &ticket));
        assert_eq!(h.call(5, "", &old).await?, [0]);
        h.slots.log_out(accepted, number);
        assert!(h.plays(0));
        // A login without a browser ends the rights of every browser.
        let answer = h.call(2, "Player", PASSWORD).await?;
        assert!(h.play(0, &answer[1..]));
        assert_eq!(h.call(5, "", &new).await?, [0]);
        assert!(h.plays(0));

        // What the client keeps works once, for its own name, and not after a ban.
        let grant = |h: &House| -> Result<Vec<u8>> {
            let vault = h.desk.remembered.as_ref().unwrap();
            Ok(locked(vault)?.issue_verified(id)?.expose_bytes().to_vec())
        };
        let kept = grant(&h)?;
        assert_eq!(h.call(6, "Other", &kept).await?, [0]);
        let answer = h.call(6, "pLAYER", &kept).await?;
        assert_eq!(h.call(6, "Player", &kept).await?, [0]);
        let (ticket, _) = House::split(&h.call(4, "", &answer[1..]).await?);
        assert!(h.play(0, &ticket));
        let kept = grant(&h)?;
        h.slots.revoke(id);
        assert!(!h.plays(0));
        assert_eq!(h.call(6, "Player", &kept).await?, [0]);

        // The reason comes only with the operation that asks for it.
        let wrong = b"a wrong passphrase";
        assert_eq!(h.call(7, "Nobody", PASSWORD).await?, [0, 1]);
        assert_eq!(h.call(7, "Player", wrong).await?, [0, 2]);
        assert_eq!(h.call(3, "Nobody", PASSWORD).await?, [0]);
        let (ticket, browser) = House::split(&h.call(7, "Player", PASSWORD).await?);
        assert!(h.play(0, &ticket));
        // Somebody else's password check does not make this one wrong.
        let busy = h.desk.worker.clone().try_acquire_owned()?;
        assert_eq!(h.call(7, "Player", wrong).await?, [0, 0]);
        drop(busy);

        // Without the game nobody can confirm a logout, so nobody claims to.
        h.rx.close();
        assert!(h.call(5, "", &browser).await?.is_empty());
        assert_eq!(h.call(3, "Player", PASSWORD).await?, [0]);
        assert_eq!(h.call(3, "Player", b"a wrong passphrase").await?, [0]);
        Ok(())
    }

    #[tokio::test]
    async fn silent_control_clients_do_not_delay_a_login() -> Result<()> {
        // The usual directory is too long for the name of a socket on macOS.
        let root = Path::new("/tmp").canonicalize()?.join(format!(
            "kelp-slow-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        accounts::initialize(&root)?;
        let slots = connections().await?;
        let store = Store(slots.ledger.records());
        let path = root.join("control.sock");
        let listener = UnixListener::bind(&path)?;
        let (tx, _rx) = mpsc::channel(1);
        let clients = async {
            // One says nothing, one stops within the password.
            let mut silent = UnixStream::connect(&path).await?;
            let mut partial = UnixStream::connect(&path).await?;
            partial.write_all(b"\x01\x04\x0cTesttest").await?;
            let mut login = UnixStream::connect(&path).await?;
            // Nobody has this name, so no password is hashed, which can take longer than
            // the others may stay silent when the machine is busy.
            login.write_all(b"\x02\x04\x0cTesttest-pass-12").await?;
            assert_eq!(login.read_u8().await?, 0);
            // They are still open, so the answer did not wait for them to give up.
            let mut byte = [0];
            assert!(silent.try_read(&mut byte).is_err());
            assert!(partial.try_read(&mut byte).is_err());
            // Both are refused in the end.
            assert_eq!(silent.read_u8().await?, 0);
            assert_eq!(partial.read_u8().await?, 0);
            Result::Ok(())
        };
        let outcome = timeout(Duration::from_secs(40), async {
            tokio::select! {
                result = control(listener, desk(&store, tx)?) => result,
                result = clients => result,
            }
        })
        .await?;
        std::fs::remove_dir_all(root)?;
        outcome
    }

    /// Refused in the end, but at once, because nobody has these names and tokens.
    #[tokio::test]
    async fn a_flood_of_passwords_does_not_hold_up_a_token() -> Result<()> {
        let root = Path::new("/tmp")
            .canonicalize()?
            .join(format!("kelp-flood-{}", accounts::random_id()?.get()));
        accounts::initialize(&root)?;
        let slots = connections().await?;
        let store = Store(slots.ledger.records());
        let path = root.join("control.sock");
        let listener = UnixListener::bind(&path)?;
        let (tx, _rx) = mpsc::channel(1);
        let clients = async {
            let mut flood = JoinSet::new();
            for _ in 0..3 * lines::ROOM {
                let mut one = UnixStream::connect(&path).await?;
                one.write_all(b"\x02\x04\x0cTesttest-pass-12").await?;
                flood.spawn(async move { one.read_u8().await.map(|_| Instant::now()) });
            }
            tokio::time::sleep(3 * PAUSE).await;
            let begun = Instant::now();
            let mut token = UnixStream::connect(&path).await?;
            let mut wire = vec![4, 0, 64];
            wire.extend([b'x'; 64]);
            token.write_all(&wire).await?;
            token.shutdown().await?;
            let _ = token.read_u8().await;
            let waited = begun.elapsed();
            let mut later = 0;
            while let Some(done) = flood.join_next().await {
                later += usize::from(done?? > begun + waited);
            }
            // Behind the one that was being answered, and before nearly all of the others.
            assert!(later >= lines::ROOM / 2, "{later} after {waited:?}");
            Result::Ok(())
        };
        let outcome = timeout(Duration::from_secs(40), async {
            tokio::select! {
                result = control(listener, desk(&store, tx)?) => result,
                result = clients => result,
            }
        })
        .await?;
        std::fs::remove_dir_all(root)?;
        outcome
    }

    #[tokio::test]
    async fn control_to_world() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let mut slots = connections().await?;
        let store = Store(slots.ledger.records());
        let (tx, mut rx) = mpsc::channel(1);
        let mut desk = desk(&store, tx)?;
        let worker = desk.worker.clone();
        let (mut a, mut b) = UnixStream::pair()?;
        let busy = worker.acquire().await?;
        a.write_all(b"\x01\x04\x0cTesttest-pass-12").await?;
        assert!(request(&mut b, &mut desk).await.is_err());
        assert!(!store.exists("Test").await?);
        drop(busy);
        a.write_all(b"\x01\x04\x0cTesttest-pass-12").await?;
        request(&mut b, &mut desk).await?;
        assert_eq!(a.read_u8().await?, 1);
        a.write_all(b"\x02\x04\x0cTestbad--pass-12").await?;
        assert!(request(&mut b, &mut desk).await.is_err());
        assert!(rx.try_recv().is_err());
        a.write_all(b"\x02\x04\x0cTesttest-pass-12").await?;
        let deliver = async {
            let Some(Control::Login(verified, _, reply)) = rx.recv().await else {
                panic!("expected login")
            };
            assert!(reply.send(slots.gate.local_ticket(verified).ok()).is_ok());
        };
        // Match the control socket budget, including password verification.
        let (outcome, ()) = timeout(Duration::from_secs(10), async {
            tokio::join!(request(&mut b, &mut desk), deliver)
        })
        .await?;
        outcome?;
        let mut login = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        let n = usize::from(a.read_u8().await?);
        let offset = login.len();
        login.resize(offset + n, 0);
        a.read_exact(&mut login[offset..]).await?;
        assert_eq!(&*slots.event(state, 1, 0, &[], 0)?, &[1, 0, 0, 0, 0]);
        let position = slots.event(state, 3, 0, &login, 0)?;
        assert_eq!(position.len(), 61);
        slots.event(state, 1, 1, &[], 0)?;
        assert!(slots.event(state, 3, 1, &login, 0).is_err());
        assert_eq!(slots.event(state, 3, 0, &position, 1)?.len(), 61);
        assert!(slots.event(state, 3, 0, &position, 1)?.is_empty());
        slots.event(state, 2, 0, &[], 2)?;
        assert!(state.players.is_empty());
        Ok(())
    }
}
