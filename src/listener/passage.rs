//! Doors and portals that lead somewhere, and the markers where one can arrive. What a door
//! knows belongs to its tile like the text of a sign.
use super::signs::Words;
use super::*;
use crate::permissions::WorldAction;
use crate::text::TextRules;

/// Shown on a door instead of its destination.
pub(super) const NAME: TextRules = TextRules::line(0, 32);
/// A world and an ID of at most 24 letters each, with a colon between them.
pub(super) const TARGET: TextRules = TextRules::line(0, 49);
pub(super) const ID: TextRules = TextRules::line(0, 24);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Passage {
    pub name: String,
    /// `WORLD`, `WORLD:ID`, `:ID` for a door in the same world, or nothing.
    pub to: String,
    pub id: String,
    /// Only for those who may build here.
    pub closed: bool,
}

/// Where a door leads: another world, and a door or marker there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Target {
    pub world: Option<WorldId>,
    pub id: Option<String>,
}

fn is_id(text: &str) -> bool {
    text.len() <= 24 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Target {
    pub fn read(text: &str) -> ComfortResult<Self> {
        let bad = || {
            ComfortError::validation(
                "A destination is WORLD, WORLD:ID or :ID, in letters and digits.",
            )
        };
        let (world, id) = text.split_once(':').unwrap_or((text, ""));
        if !is_id(id) || !is_id(world) {
            return Err(bad());
        }
        let world = match world {
            "" => None,
            name => {
                Some(destination(&format!("action|join_request\nname|{name}")).ok_or_else(bad)?)
            }
        };
        let id = (!id.is_empty()).then(|| id.to_ascii_uppercase());
        Ok(Self { world, id })
    }
}

impl Passage {
    /// As typed into the question, in the form in which it is stored.
    pub fn new(name: &str, to: &str, id: &str, closed: bool) -> Self {
        Self {
            name: name.trim().into(),
            to: to.trim().to_ascii_uppercase(),
            id: id.trim().to_ascii_uppercase(),
            closed,
        }
    }
    pub fn check(&self) -> ComfortResult<()> {
        NAME.check(&self.name)?;
        TARGET.check(&self.to)?;
        Target::read(&self.to)?;
        match is_id(&self.id) {
            true => Ok(()),
            false => Err(ComfortError::validation(
                "An ID has up to 24 letters and digits.",
            )),
        }
    }
    /// What everyone reads on the door. The ID behind the colon is nobody's business.
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match self.to.split_once(':') {
            Some(("", _)) => String::new(),
            Some((world, _)) => format!("{world}..."),
            None => self.to.clone(),
        }
    }
}

impl Connections {
    /// The player asks to go through the door they stand at, or touches a checkpoint. None if
    /// there is neither.
    pub(super) async fn through(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (x, y): (u32, u32),
        tick: u64,
    ) -> Option<ComfortResult<Arc<[u8]>>> {
        let (player, here) = self.here(state, slot)?;
        let map = state.worlds.get(&here)?;
        let raw = map.get_tile(x, y)?.fg_raw;
        if blocks::find(raw).is_some_and(|b| b.kind == blocks::Kind::Checkpoint) {
            let body = state.players.get(&player)?.body;
            if !terrain::touches(body, x, y) {
                return None;
            }
            let packet = crate::logon::respawns_at(player.get() as u32, x + y * map.width_tiles());
            self.touched[slot] = Some((here, (x, y)));
            return Some(Ok(packet.into()));
        }
        blocks::find(raw).filter(|b| b.kind == blocks::Kind::Door)?;
        // The client stands still until it hears how this ends.
        let release = crate::logon::release(player.get() as u32);
        let refused = |text: &str| -> Arc<[u8]> {
            let [thaw, zoom] = &release;
            crate::logon::ordered_packets(&[&crate::logon::overlay(text), thaw, zoom]).into()
        };
        if !terrain::touches(state.players.get(&player)?.body, x, y) {
            return Some(Ok(refused("You are too far away.")));
        }
        let Some(Words::Passage(door)) = self.ledger.words(&here, (x, y)).await else {
            return None;
        };
        let build = WorldAction::ModifyObjects;
        if door.closed
            && self
                .ledger
                .may(account, &here, build, (x, y))
                .await
                .is_err()
        {
            return Some(Ok(refused("The door is locked.")));
        }
        let target = match Target::read(&door.to) {
            Ok(target) => target,
            Err(e) => return Some(Ok(refused(e.message()))),
        };
        let Some(to) = target.world.filter(|w| *w != here) else {
            let arrived = self.come_out(state, slot, target.id.as_deref(), tick).await;
            return Some(arrived.map(|packet| match packet {
                Some(packet) => {
                    self.show(state, &here, &packet);
                    crate::logon::ordered_packets(&[&release[0], &release[1]]).into()
                }
                None => refused("Nothing is behind this door."),
            }));
        };
        let now = ledger::now_ms();
        let free = match self.may_visit(state, &to, account).await {
            Ok(()) => self.journeys.pass(account, now),
            Err(e) => Err(e),
        };
        if let Err(e) = free {
            return Some(Ok(refused(e.message())));
        }
        let answer = match self.travel(store, state, slot, to.clone(), tick).await {
            Ok(answer) => answer,
            Err(e) => return Some(Err(e)),
        };
        // Only somebody who got in learns whether the ID is there.
        let inside = self.here(state, slot).is_some_and(|(_, w)| w == to);
        if !inside || target.id.is_none() {
            return Some(Ok(answer));
        }
        let arrived = self.come_out(state, slot, target.id.as_deref(), tick).await;
        Some(arrived.map(|packet| match packet {
            Some(packet) => crate::logon::followed(&answer, &packet).into(),
            None => answer,
        }))
    }

    /// The checkpoint that a player touched last, if it is still there and nothing hurts them
    /// right below it.
    pub(super) fn touched_point(
        &self,
        state: &EngineState,
        slot: usize,
        world: &WorldId,
    ) -> Option<(f32, f32)> {
        let (_, (x, y)) = self.touched[slot].as_ref().filter(|(w, _)| w == world)?;
        let map = state.worlds.get(world)?;
        let raw = map.get_tile(*x, *y)?.fg_raw;
        blocks::find(raw).filter(|b| b.kind == blocks::Kind::Checkpoint)?;
        let below = map.get_tile(*x, y + 1).map_or(0, |t| t.fg_raw);
        (!blocks::hurts(below)).then(|| terrain::inside(*x, *y))
    }

    /// Puts a player at the door or marker with this ID, or at the entrance if there is none.
    /// Returns what clients have to hear, or nothing if there is no room.
    async fn come_out(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        id: Option<&str>,
        tick: u64,
    ) -> ComfortResult<Option<Vec<u8>>> {
        let missing = || ComfortError::not_found("player");
        let (player, world) = self.here(state, slot).ok_or_else(missing)?;
        let place = match id {
            Some(id) => self.ledger.landing(&world, id).await,
            None => None,
        };
        if id.is_some() && place.is_none() {
            let text = "There is no door with this ID, so you are at the entrance.";
            self.hub.push(1 << slot, crate::logon::console(text));
        }
        let at = match place {
            Some((x, y)) => Some(terrain::inside(x, y)),
            None => terrain::safe_position(state, &world, Some(player))?,
        };
        let Some((x, y)) = at else {
            return Ok(None);
        };
        state.teleport_player(player, x, y)?;
        self.last[slot] = Some(tick);
        Ok(Some(crate::logon::reposition(player.get() as u32, x, y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_name_a_world_an_id_or_both() {
        let read = |text| Target::read(text).map(|t| (t.world.map(|w| w.to_string()), t.id));
        let (cove, a1) = (Some("COVE".to_owned()), Some("A1".to_owned()));
        assert_eq!(read("").unwrap(), (None, None));
        assert_eq!(read("COVE").unwrap(), (cove.clone(), None));
        assert_eq!(read("COVE:a1").unwrap(), (cove, a1.clone()));
        assert_eq!(read(":A1").unwrap(), (None, a1));
        for bad in ["TWO WORDS", "COVE:A:B", "COVE:A-1", "A\nB", &"X".repeat(25)] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_door_shows_its_name_or_its_world_but_never_an_id() {
        let label = |name, to| Passage::new(name, to, "home", false).label();
        assert_eq!(label(" Shop ", "cove:secret"), "Shop");
        assert_eq!(label("", "cove:secret"), "COVE...");
        assert_eq!(
            (label("", "cove"), label("", ":secret")),
            ("COVE".into(), "".into())
        );
        assert!(Passage::new("", "", "no-dash", false).check().is_err());
        assert!(Passage::new(&"x".repeat(33), "", "", false)
            .check()
            .is_err());
    }
}
