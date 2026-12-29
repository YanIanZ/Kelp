//! One owner for transport peer generations and authenticated gameplay grants.
use crate::{
    auth::Sessions,
    protocol::{self, Payload},
};
use comfort::prelude::*;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    slot: u32,
    generation: u64,
}

impl Peer {
    #[cfg(unix)]
    pub(crate) fn session(self) -> ComfortResult<SessionId> {
        SessionId::new(self.generation).ok_or_else(denied)
    }
}

struct Entry {
    generation: u64,
    opened: Instant,
    grant: Option<SecretValue>,
    player: Option<PlayerId>,
    edited: Option<TickNumber>,
}

struct Transfer {
    /// Known only to the client that is told to reconnect.
    token: String,
    issued: Instant,
    grant: SecretValue,
}

pub struct Admission {
    transfers: Vec<Transfer>,
    sessions: Sessions,
    entries: HashMap<u32, Entry>,
    limit: usize,
    protocol: u32,
}

fn denied() -> ComfortError {
    ComfortError::unauthorized("connection not authorized")
}

impl Admission {
    pub fn new(limit: usize, protocol: u32) -> ComfortResult<Self> {
        if protocol == 0 {
            return Err(ComfortError::config("missing protocol version"));
        }
        Ok(Self {
            sessions: Sessions::new(limit)?,
            transfers: Vec::new(),
            entries: HashMap::new(),
            limit,
            protocol,
        })
    }

    /// Called only by the trusted password-verification worker. Never take
    /// the account or stored hash from the packet.
    pub fn issue(
        &mut self,
        id: AccountId,
        phc: &str,
        password: &SecretValue,
    ) -> ComfortResult<SecretValue> {
        self.sessions.login(id, phc, password)
    }

    #[cfg(unix)]
    pub(crate) fn revoke_account(&mut self, id: AccountId) {
        self.sessions.revoke_account(id);
    }

    #[cfg(unix)]
    pub(crate) fn local_ticket(
        &mut self,
        verified: crate::listener::Verified,
    ) -> ComfortResult<SecretValue> {
        self.sessions.issue_verified(verified.id())
    }

    pub fn connect(&mut self, slot: u32) -> ComfortResult<Peer> {
        if self.entries.len() >= self.limit || self.entries.contains_key(&slot) {
            return Err(denied());
        }
        // A delayed task from an old transport owner must never alias a new one.
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        let generation = GENERATION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| denied())?;
        self.entries.insert(
            slot,
            Entry {
                generation,
                opened: Instant::now(),
                grant: None,
                player: None,
                edited: None,
            },
        );
        Ok(Peer { slot, generation })
    }

    fn entry(&self, peer: Peer) -> ComfortResult<&Entry> {
        self.entries
            .get(&peer.slot)
            .filter(|e| e.generation == peer.generation)
            .ok_or_else(denied)
    }

    /// Consume the one-time Comfort ticket, keeping the replacement server-side.
    /// Legacy credential-bearing envelopes are never interpreted as grants.
    pub fn login(&mut self, peer: Peer, channel: u8, wire: &[u8]) -> ComfortResult<AccountId> {
        let entry = self.entry(peer)?;
        if channel != 0
            || entry.grant.is_some()
            || entry.opened.elapsed() >= Duration::from_secs(10)
        {
            return Err(denied());
        }
        let (version, token) = protocol::login_fields(wire).map_err(|_| denied())?;
        if version != self.protocol || token.len() > 128 || token.trim() != token {
            return Err(denied());
        }
        let token = SecretValue::new(token.as_bytes().to_vec());
        let account = self
            .sessions
            .authorize(&token, Permission::GameplayConnect)?;
        let grant = self.sessions.reconnect(&token)?;
        self.entries.get_mut(&peer.slot).ok_or_else(denied)?.grant = Some(grant);
        Ok(account)
    }

    /// Moves a login to the connection that presents the returned token within ten
    /// seconds. This connection is good for nothing from now on.
    #[cfg(unix)]
    pub(crate) fn redirect(&mut self, peer: Peer) -> ComfortResult<String> {
        use std::io::Read;
        if self.transfers.len() >= self.limit || self.entry(peer)?.player.is_some() {
            return Err(denied());
        }
        let mut bytes = [0; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|_| denied())?;
        let token = format!("{:032x}", u128::from_le_bytes(bytes));
        let entry = self.entries.get_mut(&peer.slot).ok_or_else(denied)?;
        let grant = entry.grant.take().ok_or_else(denied)?;
        // Time for the client to leave by itself.
        entry.opened = Instant::now();
        self.transfers.push(Transfer {
            token: token.clone(),
            issued: Instant::now(),
            grant,
        });
        Ok(token)
    }

    /// A login with a ticket, or the second half of a redirected one.
    #[cfg(unix)]
    pub(crate) fn redirected_login(
        &mut self,
        peer: Peer,
        wire: &[u8],
    ) -> ComfortResult<(AccountId, bool)> {
        let Payload::Text(2, text) = protocol::decode(0, wire)? else {
            return Err(denied());
        };
        let has = |prefix: &str| text.lines().any(|line| line.starts_with(prefix));
        if !has("UUIDToken|H1.") {
            return self.login(peer, 0, wire).map(|id| (id, false));
        }
        let entry = self.entry(peer)?;
        if entry.grant.is_some()
            || entry.opened.elapsed() >= Duration::from_secs(10)
            || has("ltoken|")
        {
            return Err(denied());
        }
        let field = |prefix: &str| {
            let mut found = text.lines().filter_map(|line| line.strip_prefix(prefix));
            let value = found.next().ok_or_else(denied)?;
            match found.next() {
                None => Ok(value),
                Some(_) => Err(denied()),
            }
        };
        if field("protocol|")?.parse() != Ok(self.protocol) {
            return Err(denied());
        }
        let token = field("UUIDToken|H1.")?.as_bytes();
        let index = self
            .transfers
            .iter()
            .position(|x| {
                crate::auth::same(x.token.as_bytes(), token)
                    && x.issued.elapsed() < Duration::from_secs(10)
            })
            .ok_or_else(denied)?;
        let grant = self.transfers.swap_remove(index).grant;
        let account = self
            .sessions
            .authorize(&grant, Permission::GameplayConnect)?;
        self.entries.get_mut(&peer.slot).ok_or_else(denied)?.grant =
            Some(self.sessions.reconnect(&grant)?);
        Ok((account, true))
    }

    pub fn authorize(&self, peer: Peer, permission: Permission) -> ComfortResult<AccountId> {
        let grant = self.entry(peer)?.grant.as_ref().ok_or_else(denied)?;
        self.sessions.authorize(grant, permission)
    }

    pub fn receive<'a>(
        &self,
        peer: Peer,
        channel: u8,
        wire: &'a [u8],
    ) -> ComfortResult<(AccountId, Payload<'a>)> {
        let account = self.authorize(peer, Permission::GameplayConnect)?;
        let payload = protocol::decode(channel, wire)?;
        if let Payload::Text(_, text) = &payload {
            if text.lines().any(|line| line.starts_with("ltoken|")) {
                return Err(denied());
            }
        }
        Ok((account, payload))
    }

    /// The world and spawn come from trusted server state after access checks.
    pub fn spawn(
        &mut self,
        state: &mut EngineState,
        peer: Peer,
        world: WorldId,
        x: f32,
        y: f32,
    ) -> ComfortResult<PlayerId> {
        self.authorize(peer, Permission::GameplayConnect)?;
        if self.entry(peer)?.player.is_some() {
            return Err(denied());
        }
        let session = SessionId::new(peer.generation).ok_or_else(denied)?;
        let player = state.spawn_player(session, world, x, y)?;
        self.entries.get_mut(&peer.slot).ok_or_else(denied)?.player = Some(player);
        Ok(player)
    }

    #[cfg(unix)]
    pub(crate) fn player_id(&self, peer: Peer) -> Option<PlayerId> {
        self.entry(peer).ok()?.player
    }

    /// Apply one motion sample for the authenticated owner only.
    pub fn movement(
        &self,
        state: &mut EngineState,
        peer: Peer,
        channel: u8,
        wire: &[u8],
    ) -> ComfortResult<PlayerId> {
        self.authorize(peer, Permission::GameplayConnect)?;
        if channel != 0 {
            return Err(denied());
        }
        let player = self.entry(peer)?.player.ok_or_else(denied)?;
        if state.players.get(&player).map(|p| p.session_id) != SessionId::new(peer.generation) {
            return Err(denied());
        }
        crate::motion::apply(state, player, wire)?;
        Ok(player)
    }

    pub fn edit_tile(
        &mut self,
        state: &mut EngineState,
        peer: Peer,
        x: u32,
        y: u32,
        action: crate::building::Edit,
    ) -> ComfortResult<()> {
        self.authorize(peer, Permission::GameplayConnect)?;
        let entry = self.entry(peer)?;
        if entry.edited == Some(state.current_tick) {
            return Err(denied());
        }
        let player = entry.player.ok_or_else(denied)?;
        let session = SessionId::new(peer.generation).ok_or_else(denied)?;
        self.entries.get_mut(&peer.slot).ok_or_else(denied)?.edited = Some(state.current_tick);
        crate::building::edit(state, player, session, x, y, action)
    }

    fn release(state: &mut EngineState, entry: &Entry) {
        if let Some(id) = entry.player {
            if let Some(p) = state.players.get(&id) {
                if Some(p.session_id) == SessionId::new(entry.generation) {
                    state.despawn_player(id);
                }
            }
        }
    }

    pub(crate) fn leave_world(&mut self, state: &mut EngineState, peer: Peer) -> ComfortResult<()> {
        Self::release(state, self.entry(peer)?);
        self.entries.get_mut(&peer.slot).ok_or_else(denied)?.player = None;
        Ok(())
    }

    pub fn disconnect(&mut self, state: &mut EngineState, peer: Peer) -> ComfortResult<()> {
        self.entry(peer)?;
        let entry = self.entries.remove(&peer.slot).ok_or_else(denied)?;
        Self::release(state, &entry);
        if let Some(grant) = entry.grant {
            self.sessions.logout(&grant)?;
        }
        Ok(())
    }

    /// Invoke from the transport timer and close each returned connection. Sessions of
    /// connected players are extended. Unused tickets and handoffs keep their deadline.
    pub fn expire(&mut self, state: &mut EngineState) -> Vec<Peer> {
        self.transfers.retain(|x| {
            if x.issued.elapsed() >= Duration::from_secs(10) {
                let _ = self.sessions.logout(&x.grant);
                false
            } else {
                true
            }
        });
        let mut closed = Vec::new();
        self.entries.retain(|&slot, e| {
            let active = match &e.grant {
                Some(t) => match self.sessions.extend(t) {
                    Ok(fresh) => {
                        e.grant = fresh.or(e.grant.take());
                        true
                    }
                    Err(_) => false,
                },
                None => e.opened.elapsed() < Duration::from_secs(10),
            };
            if !active {
                Self::release(state, e);
                closed.push(Peer {
                    slot,
                    generation: e.generation,
                })
            }
            active
        });
        closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[tokio::test]
    async fn single_use_handoff() -> ComfortResult<()> {
        let mut gate = Admission::new(64, 230)?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = AccountId::new(7).unwrap();
        for case in ["valid", "expired", "revoked"] {
            let original = gate.connect(0)?;
            gate.entries.get_mut(&0).unwrap().grant = Some(gate.sessions.issue_verified(id)?);
            let token = gate.redirect(original)?;
            assert!(gate
                .authorize(original, Permission::GameplayConnect)
                .is_err());
            gate.disconnect(engine.state_mut(), original)?;
            let peer = gate.connect(0)?;
            let wire = format!("\x02\0\0\0protocol|230\nUUIDToken|H1.{token}");
            for bad in [
                format!("{wire}\nUUIDToken|H1.{token}"),
                format!("{wire}\nltoken|{token}"),
                wire.replace("protocol|230", "protocol|228"),
                wire.replace(&token, &"0".repeat(32)),
                wire.replace(&token, ""),
            ] {
                assert!(gate.redirected_login(peer, bad.as_bytes()).is_err());
            }
            match case {
                "expired" => gate.transfers[0].issued -= Duration::from_secs(11),
                "revoked" => gate.revoke_account(id),
                _ => (),
            }
            let result = gate.redirected_login(peer, wire.as_bytes());
            if case == "valid" {
                assert_eq!(result?, (id, true));
            } else {
                assert!(result.is_err());
            }
            gate.expire(engine.state_mut());
            assert!(gate.transfers.is_empty());
            gate.disconnect(engine.state_mut(), peer)?;
            let replay = gate.connect(0)?;
            assert!(gate.redirected_login(replay, wire.as_bytes()).is_err());
            gate.disconnect(engine.state_mut(), replay)?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn connected_players_stay_until_revoked() -> ComfortResult<()> {
        const MINUTE: u64 = 60_000;
        let mut gate = Admission::new(64, 230)?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let [playing, waiting] = [7, 8].map(|n| AccountId::new(n).unwrap());
        let wire = |t: &SecretValue| {
            let mut wire = b"\x02\0\0\0protocol|230\nltoken|".to_vec();
            wire.extend(t.expose_bytes());
            wire
        };
        let ticket = gate.sessions.issue_verified(playing)?;
        let unused = gate.sessions.issue_verified(waiting)?;
        let peer = gate.connect(0)?;
        gate.login(peer, 0, &wire(&ticket))?;
        let player = gate.spawn(state, peer, WorldId::parse("KELP")?, 0.0, 0.0)?;
        for _ in 0..180 {
            gate.sessions.ahead += MINUTE;
            assert!(gate.expire(state).is_empty());
            assert!(gate.authorize(peer, Permission::GameplayConnect)? == playing);
        }
        assert!(state.players.contains_key(&player));
        // Nobody connected with this ticket, so it ended on time.
        let late = gate.connect(1)?;
        assert!(gate.login(late, 0, &wire(&unused)).is_err());
        gate.disconnect(state, late)?;
        // A logout or ban wins, also when an extension is due.
        gate.sessions.ahead += 8 * MINUTE;
        gate.sessions.revoke_account(playing);
        assert!(gate.expire(state) == vec![peer]);
        assert!(state.players.is_empty());
        // Without the timer nothing is extended.
        let ticket = gate.sessions.issue_verified(playing)?;
        let peer = gate.connect(0)?;
        gate.login(peer, 0, &wire(&ticket))?;
        gate.sessions.ahead += 15 * MINUTE;
        assert!(gate.expire(state) == vec![peer]);
        Ok(())
    }

    #[tokio::test]
    async fn deadline_and_budget() -> ComfortResult<()> {
        let mut gate = Admission::new(64, 228)?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let first = gate.connect(0)?;
        let mut other = Admission::new(64, 228)?;
        let foreign = other.connect(0)?;
        assert!(gate.disconnect(state, foreign).is_err());
        assert!(other.disconnect(state, first).is_err());
        for n in 1..64 {
            gate.connect(n)?;
        }
        assert!(gate.connect(64).is_err());
        gate.entries.get_mut(&0).unwrap().opened -= Duration::from_secs(11);
        assert!(gate.expire(state) == vec![first]);
        let new = gate.connect(0)?;
        assert!(gate.disconnect(state, first).is_err());
        gate.disconnect(state, new)?;
        Ok(())
    }
}
