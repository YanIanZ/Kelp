use super::player::*;
use crate::base::{
    AccountId, ComfortError, ComfortResult, Cooldowns, PlayerId, SessionId, Vec2, WorldId,
};
use crate::messages::Recipient;
use crate::text::normalize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    /// Authenticated, not in a world.
    Lobby,
    InWorld,
    /// Connection lost. State is held until the grace period ends.
    Disconnected {
        until: u64,
    },
}

struct Entry {
    player: Player,
    disconnected_until: Option<u64>,
}

/// Connected players by ID, session, account and name. One per account.
pub struct PlayerManager {
    players: BTreeMap<PlayerId, Entry>,
    sessions: BTreeMap<SessionId, PlayerId>,
    accounts: BTreeMap<AccountId, PlayerId>,
    names: BTreeMap<String, PlayerId>,
    next: u64,
    grace_ms: u64,
}

impl PlayerManager {
    pub fn new(grace_ms: u64) -> Self {
        Self {
            players: BTreeMap::new(),
            sessions: BTreeMap::new(),
            accounts: BTreeMap::new(),
            names: BTreeMap::new(),
            next: 0,
            grace_ms,
        }
    }

    /// Admits an authenticated session. If the account is still held after a lost
    /// connection, its live state continues and `data` is ignored. A second
    /// concurrent login is refused.
    pub fn connect(&mut self, session: SessionId, data: PlayerSnapshot) -> ComfortResult<PlayerId> {
        data.validate()?;
        if self.sessions.contains_key(&session) {
            return Err(ComfortError::conflict("session is already in use"));
        }
        if let Some(&id) = self.accounts.get(&data.account) {
            let entry = self
                .players
                .get_mut(&id)
                .ok_or_else(|| ComfortError::internal("player index"))?;
            if entry.disconnected_until.take().is_none() {
                return Err(ComfortError::conflict("account is already online"));
            }
            entry.player.session = session;
            self.sessions.insert(session, id);
            return Ok(id);
        }
        let name = normalize(&data.name);
        if self.names.contains_key(&name) {
            return Err(ComfortError::conflict("name is already in use"));
        }
        self.next += 1;
        let id = PlayerId::new(self.next).ok_or_else(|| ComfortError::internal("player ID"))?;
        self.sessions.insert(session, id);
        self.accounts.insert(data.account, id);
        self.names.insert(name, id);
        let player = Player {
            id,
            session,
            saved: None,
            location: None,
            data,
            cooldowns: Cooldowns::new(64),
        };
        self.players.insert(
            id,
            Entry {
                player,
                disconnected_until: None,
            },
        );
        Ok(id)
    }

    /// Starts the grace period. The session can no longer act.
    pub fn disconnect(&mut self, session: SessionId, now: u64) -> ComfortResult<PlayerId> {
        let id = self
            .sessions
            .remove(&session)
            .ok_or_else(|| ComfortError::not_found("session"))?;
        if let Some(e) = self.players.get_mut(&id) {
            e.disconnected_until = Some(now.saturating_add(self.grace_ms));
            e.player.data.last_seen = now;
        }
        Ok(id)
    }

    /// Removes players whose grace period ended. Store the returned records.
    pub fn expire(&mut self, now: u64) -> Vec<PlayerSnapshot> {
        let ended: Vec<_> = self
            .players
            .iter()
            .filter(|(_, e)| e.disconnected_until.is_some_and(|t| now >= t))
            .map(|(id, _)| *id)
            .collect();
        ended
            .into_iter()
            .filter_map(|id| self.players.remove(&id))
            .map(|e| {
                self.accounts.remove(&e.player.data.account);
                self.names.remove(&normalize(&e.player.data.name));
                snapshot(&e.player)
            })
            .collect()
    }

    pub fn get(&self, id: PlayerId) -> ComfortResult<&Player> {
        self.players
            .get(&id)
            .map(|e| &e.player)
            .ok_or_else(|| ComfortError::not_found("player is not online"))
    }
    /// For game logic. Client input must go through [`Self::by_session`].
    pub fn get_mut(&mut self, id: PlayerId) -> ComfortResult<&mut Player> {
        self.players
            .get_mut(&id)
            .map(|e| &mut e.player)
            .ok_or_else(|| ComfortError::not_found("player is not online"))
    }
    /// Player controlled by a live session.
    pub fn by_session(&self, session: SessionId) -> ComfortResult<PlayerId> {
        self.sessions
            .get(&session)
            .copied()
            .ok_or_else(|| ComfortError::unauthorized("no player for session"))
    }
    pub fn by_name(&self, name: &str) -> Option<PlayerId> {
        self.names.get(&normalize(name)).copied()
    }
    pub fn by_account(&self, account: AccountId) -> Option<PlayerId> {
        self.accounts.get(&account).copied()
    }
    pub fn state(&self, id: PlayerId) -> ComfortResult<PlayerState> {
        let e = self
            .players
            .get(&id)
            .ok_or_else(|| ComfortError::not_found("player is not online"))?;
        Ok(match (e.disconnected_until, &e.player.location) {
            (Some(until), _) => PlayerState::Disconnected { until },
            (None, Some(_)) => PlayerState::InWorld,
            (None, None) => PlayerState::Lobby,
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = &Player> {
        self.players.values().map(|e| &e.player)
    }
    pub fn in_world<'a>(&'a self, world: &'a WorldId) -> impl Iterator<Item = &'a Player> {
        self.iter()
            .filter(move |p| p.location.as_ref().is_some_and(|l| l.world == *world))
    }

    /// Enters, changes or leaves a world. The caller has checked access and
    /// that the position is safe. Returns the previous location.
    pub fn relocate(
        &mut self,
        id: PlayerId,
        to: Option<Location>,
    ) -> ComfortResult<Option<Location>> {
        if to.as_ref().is_some_and(|l| !l.position.is_finite()) {
            return Err(ComfortError::validation("position must be finite"));
        }
        let player = self.get_mut(id)?;
        Ok(std::mem::replace(&mut player.location, to))
    }
    /// Moves within the current world.
    pub fn teleport(&mut self, id: PlayerId, position: Vec2) -> ComfortResult<()> {
        let player = self.get(id)?;
        let world = player
            .location
            .as_ref()
            .ok_or_else(|| ComfortError::conflict("player is not in a world"))?
            .world
            .clone();
        self.relocate(id, Some(Location { world, position }))
            .map(drop)
    }

    /// Record to store, or `None` if nothing changed since the last save.
    pub fn unsaved(&self, id: PlayerId) -> ComfortResult<Option<PlayerSnapshot>> {
        let player = self.get(id)?;
        let current = snapshot(player);
        Ok((player.saved.as_ref() != Some(&current)).then_some(current))
    }
    /// Reports that a record from [`Self::unsaved`] is durable.
    pub fn saved(&mut self, id: PlayerId, record: PlayerSnapshot) -> ComfortResult<()> {
        self.get_mut(id)?.saved = Some(record);
        Ok(())
    }

    /// Message targets: everyone with a live connection.
    pub fn recipients(&self) -> impl Iterator<Item = Recipient> + '_ {
        self.players
            .values()
            .filter(|e| e.disconnected_until.is_none())
            .map(|e| Recipient {
                player: e.player.id,
                account: e.player.data.account,
                language: e.player.data.settings.language.clone(),
                location: e.player.location.clone(),
            })
    }
}

fn snapshot(p: &Player) -> PlayerSnapshot {
    let mut data = p.data.clone();
    data.location = p.location.clone().or(data.location);
    data
}
