//! Each configured world has an independent authoritative roster.
use super::{Connections, LIMIT};
use comfort::prelude::*;

#[derive(Default)]
pub(super) struct View {
    rosters: std::collections::BTreeMap<WorldId, Roster>,
}

struct Roster {
    ids: [Option<PlayerId>; LIMIT],
}

impl Default for Roster {
    fn default() -> Self {
        Self { ids: [None; LIMIT] }
    }
}

#[derive(Default)]
pub(super) struct Frames {
    pub count: u8,
    pub bytes: Vec<u8>,
}

impl Frames {
    pub(super) fn push(&mut self, recipients: u64, packet: &[u8]) {
        if recipients == 0 {
            return;
        }
        // Only server-authored movement, tile, spawn and removal records.
        debug_assert!(packet.len() <= 512);
        self.count += 1;
        self.bytes.extend_from_slice(&recipients.to_le_bytes());
        self.bytes
            .extend_from_slice(&(packet.len() as u16).to_le_bytes());
        self.bytes.extend_from_slice(packet);
    }
}

impl Frames {
    /// A packet of any size for a single client, such as a map that was asked for
    /// earlier. Later frames of the same reply about movement belong to that client.
    pub(super) fn push_large(&mut self, slot: usize, packet: &[u8]) {
        if packet.is_empty() {
            return;
        }
        self.count += 1;
        self.bytes.extend_from_slice(&(1u64 << slot).to_le_bytes());
        self.bytes.extend_from_slice(&u16::MAX.to_le_bytes());
        self.bytes
            .extend_from_slice(&(packet.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(packet);
    }
    pub(super) fn append(&mut self, other: Self) {
        self.count += other.count;
        self.bytes.extend(other.bytes);
    }
}

impl View {
    pub(super) fn update(
        &mut self,
        peers: &Connections,
        state: &EngineState,
        slot: usize,
        response: &[u8],
    ) -> Frames {
        let mut out = Frames::default();
        for player in state.players.values() {
            self.rosters.entry(player.world_id.clone()).or_default();
        }
        self.rosters.retain(|world, roster| {
            let frames = roster.update(world.as_str(), peers, state, slot, response);
            out.count += frames.count;
            out.bytes.extend(frames.bytes);
            roster.ids.iter().any(Option::is_some)
        });
        out
    }
}

impl Roster {
    fn update(
        &mut self,
        world: &str,
        peers: &Connections,
        state: &EngineState,
        slot: usize,
        response: &[u8],
    ) -> Frames {
        let mut slots = [None; LIMIT];
        let mut members = 0u64;
        for (i, entry) in slots.iter_mut().enumerate() {
            if !peers.native_spawned[i] {
                continue;
            }
            let Some(id) = peers.peers[i].and_then(|peer| peers.gate.player_id(peer)) else {
                continue;
            };
            if state
                .players
                .get(&id)
                .is_some_and(|p| p.world_id.as_str() == world)
            {
                *entry = Some(id);
                members |= 1 << i;
            }
        }
        let mut out = Frames::default();
        let mut joining = 0u64;
        for (i, old) in self.ids.iter_mut().enumerate() {
            if *old == slots[i] {
                continue;
            }
            if slots[i].is_some() {
                joining |= 1 << i;
            }
        }
        let staying = members & !joining;
        for (i, old) in self.ids.iter_mut().enumerate() {
            if *old != slots[i] {
                if let Some(id) = *old {
                    out.push(staying, &crate::logon::remove_avatar(id.get() as u32));
                }
                *old = slots[i];
            }
        }
        if joining != 0 {
            for (i, id) in slots.iter().enumerate() {
                let Some(id) = id else { continue };
                let bit = 1u64 << i;
                let recipients = if joining & bit != 0 {
                    members & !bit
                } else {
                    joining
                };
                let body = &state.players[id].body;
                if let Some((name, badge)) = peers.tag(i) {
                    out.push(
                        recipients,
                        &crate::logon::avatar(id.get() as u32, &name, body.x, body.y, false),
                    );
                    // One byte counts the frames of a reply, so a crowd gets the least.
                    let look =
                        crate::logon::look(id.get() as u32, &peers.worn[i], &peers.mood(i), badge);
                    let skip = if members.count_ones() > 32 { 3 } else { 0 };
                    for packet in look.into_iter().skip(skip) {
                        out.push(recipients, &packet);
                    }
                    if let Some(pet) = peers.leashed(i, *id) {
                        out.push(recipients, &pet);
                    }
                    if let Some(line) = peers.line_of(i) {
                        out.push(recipients, &line.frame(*id));
                    }
                }
            }
        }
        let movement = response.len() == 61 && response.starts_with(&[4, 0, 0, 0, 0]);
        let respawn =
            response.get(67..75) == Some(b"OnSetPos") && response.starts_with(&[4, 0, 0, 0, 1]);
        if slots[slot].is_some() && (movement || respawn) {
            out.push(members & !(1u64 << slot), response);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipient_mask_and_size_match_the_pipe_contract() {
        let mut frames = Frames::default();
        let packet = crate::logon::remove_avatar(22);
        frames.push(0, &packet);
        assert!(frames.bytes.is_empty());
        frames.push(1 << 63, &packet);
        assert_eq!(frames.count, 1);
        assert_eq!(&frames.bytes[..8], &(1u64 << 63).to_le_bytes());
        assert_eq!(&frames.bytes[8..10], &(packet.len() as u16).to_le_bytes());
        assert_eq!(&frames.bytes[10..], packet);
    }
}
