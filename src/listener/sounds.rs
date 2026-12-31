//! Sounds the server asks for. Clients have the files, Kelp sends only their names. Everything
//! clients play by themselves, such as steps, punches and doors, is not repeated here.
use super::*;

/// When others enter or leave a world. A client plays them for its own player only.
pub(super) const DOOR_OPEN: &str = "audio/door_open.wav";
pub(super) const DOOR_SHUT: &str = "audio/door_shut.wav";

/// A punch at something that never breaks.
pub(super) const TOO_STRONG: &str = "audio/cant_place_tile.wav";

/// What happened. Never sent before it is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cue {
    /// S088, S138: the reward of a mission, with its title if it has one.
    Reward,
    /// S139 and S140: a title was put on or taken off.
    Title,
}
impl Cue {
    fn file(self) -> &'static str {
        match self {
            Self::Reward => "audio/achievement.wav",
            Self::Title => "audio/change_clothes.wav",
        }
    }
}

impl Connections {
    /// Plays something for one player only. Nobody hears it who is not in a world, and it is
    /// not kept for later. The text that belongs to it is sent separately.
    pub(super) fn sound(&mut self, account: AccountId, cue: Cue) {
        #[cfg(test)]
        self.hub.cues.push((account, cue));
        let there = self.slot_of(account).and_then(|i| {
            let player = self.gate.player_id(self.peers[i]?)?;
            Some((i, player))
        });
        if let Some((i, player)) = there {
            let packet = crate::logon::sound(player.get() as i32, cue.file());
            self.hub.push(1 << i, packet);
        }
    }
}
