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

struct Entry {
    generation: u64,
    opened: Instant,
    grant: Option<SecretValue>,
}

pub struct Admission {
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

    pub fn disconnect(&mut self, peer: Peer) -> ComfortResult<()> {
        self.entry(peer)?;
        let entry = self.entries.remove(&peer.slot).ok_or_else(denied)?;
        if let Some(grant) = entry.grant {
            self.sessions.logout(&grant)?;
        }
        Ok(())
    }

    /// Invoke from the transport timer and close each returned connection.
    pub fn expire(&mut self) -> Vec<Peer> {
        let mut closed = Vec::new();
        self.entries.retain(|&slot, e| {
            let active = match &e.grant {
                Some(t) => self
                    .sessions
                    .authorize(t, Permission::GameplayConnect)
                    .is_ok(),
                None => e.opened.elapsed() < Duration::from_secs(10),
            };
            if !active {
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
    #[test]
    fn deadline_and_budget() -> ComfortResult<()> {
        let mut gate = Admission::new(64, 228)?;
        let first = gate.connect(0)?;
        let mut other = Admission::new(64, 228)?;
        let foreign = other.connect(0)?;
        assert!(gate.disconnect(foreign).is_err());
        assert!(other.disconnect(first).is_err());
        for n in 1..64 {
            gate.connect(n)?;
        }
        assert!(gate.connect(64).is_err());
        gate.entries.get_mut(&0).unwrap().opened -= Duration::from_secs(11);
        assert!(gate.expire() == vec![first]);
        let new = gate.connect(0)?;
        assert!(gate.disconnect(first).is_err());
        gate.disconnect(new)?;
        Ok(())
    }
}
