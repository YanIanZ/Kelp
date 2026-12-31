//! Commands every player expects: home, travel, answers, the clock, and moving or banning
//! players in one's own world.
use super::hub::{say, Ask, Reply};
use super::*;
use crate::permissions::WorldAction;
use crate::text::format;

/// Time between two journeys, because each one loads a map. Wureta waits as long.
const TRAVEL_MS: u64 = 15_000;
/// Doors are part of how a world is played, so they wait less.
const DOOR_MS: u64 = 3_000;
/// Clocks and daily deals follow Western Indonesia.
const WIB_MS: u64 = 7 * 3_600_000;
const DAY_MS: u64 = 86_400_000;

/// Hours and minutes in Western Indonesia.
fn clock(now: u64) -> String {
    let minutes = (now + WIB_MS) % DAY_MS / 60_000;
    format!("{:02}:{:02} WIB", minutes / 60, minutes % 60)
}

/// Who left where, and until when they have to wait.
#[derive(Default)]
pub(super) struct Journeys {
    /// By slot. Chosen by a command, begun by the dispatcher.
    next: std::collections::BTreeMap<usize, WorldId>,
    /// By account, so that leaving and entering again does not help.
    wait: std::collections::BTreeMap<AccountId, u64>,
    doors: std::collections::BTreeMap<AccountId, u64>,
}
impl Journeys {
    pub(super) fn take(&mut self, slot: usize) -> Option<WorldId> {
        self.next.remove(&slot)
    }
    /// Counts a way through a door into another world.
    pub(super) fn pass(&mut self, who: AccountId, now: u64) -> ComfortResult<()> {
        self.doors.retain(|_, until| *until > now);
        if self.doors.contains_key(&who) {
            return Err(ComfortError::rate_limited("Wait a moment."));
        }
        self.doors.insert(who, now + DOOR_MS);
        Ok(())
    }
    fn begin(&mut self, slot: usize, who: AccountId, to: WorldId, now: u64) -> ComfortResult<()> {
        self.wait.retain(|_, until| *until > now);
        if let Some(until) = self.wait.get(&who) {
            let left = (until - now).div_ceil(1000);
            let text = format!("wait {left} more seconds before you travel again");
            return Err(ComfortError::rate_limited(text));
        }
        self.wait.insert(who, now + TRAVEL_MS);
        self.next.insert(slot, to);
        Ok(())
    }
}

/// The world that a player means, as a client would ask for it.
pub(super) fn named(name: &str) -> ComfortResult<WorldId> {
    destination(&format!("action|join_request\nname|{name}"))
        .ok_or_else(|| ComfortError::validation("a world has 1 to 24 letters and digits"))
}

impl Connections {
    pub(super) async fn essential(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        intent: Ask,
        now: u64,
    ) -> ComfortResult<Reply> {
        let missing = || ComfortError::not_found("player");
        let (player, here) = self.here(state, slot).ok_or_else(missing)?;
        match intent {
            Ask::Warp(name) => self.set_out(state, slot, account, &name, now).await,
            Ask::GoHome => {
                let point = self.points[slot].as_ref().map(|p| p.world.clone());
                let home = point.ok_or_else(|| {
                    ComfortError::not_found(
                        "you have no home yet. Type /sethome where it should be",
                    )
                })?;
                match home == here {
                    true => self.put_back(state, slot, player),
                    false => {
                        let name = home.as_str().to_owned();
                        self.set_out(state, slot, account, &name, now).await
                    }
                }
            }
            Ask::SetHome => Ok(Reply::Raw(self.checkpoint(state, slot, account))),
            Ask::Respawn => self.put_back(state, slot, player),
            Ask::Time => say(format!("It is {}.", clock(now))),
            Ask::Stats => {
                let players = self.writers.iter().flatten().count();
                let busy: std::collections::BTreeSet<_> =
                    state.players.values().map(|p| &p.world_id).collect();
                let up = format::duration(self.hub.since.elapsed().as_millis() as u64);
                say(format!(
                    "{players} players in {} worlds. Up for {up}. It is {}.",
                    busy.len(),
                    clock(now)
                ))
            }
            Ask::Kick(name) | Ask::Pull(name) if name.is_empty() => {
                Err(ComfortError::validation("name a player"))
            }
            Ask::Kick(ref name) | Ask::Pull(ref name) => {
                let (target, id) = self.subject(state, slot, account, name).await?;
                let pull = matches!(intent, Ask::Pull(_));
                let to = match pull {
                    true => state.players.get(&player).map(|p| (p.body.x, p.body.y)),
                    false => terrain::safe_position(state, &here, Some(id))?,
                };
                let (x, y) = to.ok_or_else(|| ComfortError::conflict("there is no room"))?;
                state.teleport_player(id, x, y)?;
                self.last[target] = Some(self.tick);
                let packet = crate::logon::reposition(id.get() as u32, x, y);
                self.show(state, &here, &packet);
                let (me, them) = (self.name_of(slot), self.name_of(target));
                let (told, answer) = match pull {
                    true => (format!("{me} pulled you."), format!("You pulled {them}.")),
                    false => (
                        format!("{me} sent you to the entrance."),
                        format!("{them} is at the entrance."),
                    ),
                };
                self.hub.push(1 << target, crate::logon::console(&told));
                say(answer)
            }
            _ => say(""),
        }
    }

    /// A player in the same world whom `account` may move.
    async fn subject(
        &self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        name: &str,
    ) -> ComfortResult<(usize, PlayerId)> {
        let missing = || ComfortError::not_found("this player is not here");
        let (_, world) = self.here(state, slot).ok_or_else(missing)?;
        let list = self.land(&world).await?.access;
        list.permit(account, WorldAction::ManageAccess)?;
        let (target, id) = (0..LIMIT)
            .filter(|&i| {
                let named = self.native_names[i].as_deref();
                named.is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .find_map(|i| {
                let (id, there) = self.here(state, i)?;
                (there == world).then_some((i, id))
            })
            .ok_or_else(missing)?;
        let them = self.writers[target].ok_or_else(missing)?;
        if them == account {
            return Err(ComfortError::validation("that is you"));
        }
        if list.level(them) >= list.level(account) {
            return Err(ComfortError::forbidden(
                "this player has an equal or higher role",
            ));
        }
        Ok((target, id))
    }

    /// Back to the checkpoint of this world, or to its entrance.
    fn put_back(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        player: PlayerId,
    ) -> ComfortResult<Reply> {
        if self.tick < self.respawn_after[slot] {
            return Err(ComfortError::rate_limited("wait a moment"));
        }
        let packet = self.respawn(state, slot, player, self.tick)?;
        Ok(Reply::Raw(packet))
    }

    /// Checks everything that can be checked before the player leaves.
    async fn set_out(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        name: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let to = named(name)?;
        if self.here(state, slot).is_some_and(|(_, w)| w == to) {
            return Err(ComfortError::conflict("you are already there"));
        }
        self.may_visit(state, &to, account).await?;
        self.journeys.begin(slot, account, to, now)?;
        say("")
    }

    /// Whether a player could enter a world that exists.
    pub(super) async fn may_visit(
        &self,
        state: &EngineState,
        to: &WorldId,
        account: AccountId,
    ) -> ComfortResult<()> {
        // Creating a world is a decision of its own, and a typing error is not one.
        if !self.ledger.knows(to).await && !Directory::public(to) {
            return Err(ComfortError::not_found(
                "there is no such world. New ones are made from the world menu",
            ));
        }
        if !self.directory.allowed(to, account) || self.is_full(state, to, account).await {
            return Err(ComfortError::forbidden("you cannot enter this world now"));
        }
        Ok(())
    }

    /// Leaves a world. Returns the menu alone, which fits into other bundles.
    fn step_out(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        peer: Peer,
    ) -> ComfortResult<Vec<u8>> {
        self.leave_to_menu(state, slot, peer)?;
        let account = self.gate.authorize(peer, Permission::GameplayConnect)?;
        Ok(self
            .directory
            .menu(state, account, Page::Home, self.personas[slot].favorites()))
    }

    /// Leaves the world and asks for the next one like a client would, with every check.
    /// If that fails, the player is in the world menu.
    pub(super) async fn travel(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        to: WorldId,
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        let missing = || ComfortError::unauthorized("missing peer");
        let peer = self.peers[slot].ok_or_else(missing)?;
        let menu = self.step_out(state, slot, peer)?;
        let wire = format!("\x02\0\0\0action|join_request\nname|{to}");
        let answer = Box::pin(self.dispatch(store, state, 3, slot, wire.as_bytes(), tick)).await?;
        Ok(match self.native_spawned[slot] {
            true => answer,
            // An empty answer means that the map comes later.
            false if answer.is_empty() => menu.into(),
            false => crate::logon::ordered_packets(&[&answer, &menu]).into(),
        })
    }

    /// Sends a player who was banned from a world to the menu.
    pub(super) fn turn_out(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        world: &WorldId,
    ) -> ComfortResult<()> {
        let Some(slot) = self.slot_of(account) else {
            return Ok(());
        };
        let there = self.here(state, slot).is_some_and(|(_, w)| w == *world);
        if let (true, Some(peer)) = (there, self.peers[slot]) {
            let menu = self.step_out(state, slot, peer)?;
            let text = format!("You were banned from {world}.");
            self.hub.push(1 << slot, crate::logon::console(&text));
            self.hub.answer(slot, menu.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_follows_western_indonesia() {
        assert_eq!(clock(0), "07:00 WIB");
        assert_eq!(clock(17 * 3_600_000 - 1), "23:59 WIB");
        assert_eq!(clock(17 * 3_600_000), "00:00 WIB");
    }

    #[tokio::test]
    async fn a_refused_journey_ends_in_the_menu() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let mut slots = super::super::tests::connections().await?;
        slots.native_logon = Some(crate::logon::acceptance(228, 0, None).into());
        let who = AccountId::new(1).unwrap();
        let token = slots.admit(Verified(who, "Player".into()), Default::default(), 0);
        let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend(token.unwrap().expose_bytes());
        slots.event(state, 1, 0, &[], 0)?;
        slots.event(state, 3, 0, &wire, 0)?;
        let store = Store(slots.ledger.records());
        let reef = WorldId::parse("REEF")?;
        let map = slots.travel(&store, state, 0, reef.clone(), 1).await?;
        // The public worlds may have to be made first, which is answered later.
        if !slots.native_spawned[0] {
            assert!(!map.is_empty());
            slots.arrivals.clear();
            slots.ledger.enter(state, &reef, None).await?;
            slots.travel(&store, state, 0, reef, 2).await?;
        }
        assert!(slots.native_spawned[0] && slots.writers[0] == Some(who));
        // Four worlds are the most, so this one is refused after the player has left.
        for name in ["ONE", "TWO", "THREE", "FOUR"] {
            slots.directory.set_owner(&WorldId::parse(name)?, who);
        }
        let to = WorldId::parse("FIVE")?;
        let answer = slots.travel(&store, state, 0, to, 3).await?;
        assert!(!slots.native_spawned[0] && slots.writers[0].is_none());
        assert!(state.players.is_empty());
        // The helper takes packets of a bundle, but no bundle inside of one.
        assert_eq!(answer[..4], *b"KLP3");
        let (mut rest, mut count) = (&answer[4..], 0);
        while !rest.is_empty() {
            let n = u32::from_le_bytes(rest[..4].try_into()?) as usize;
            assert!(n >= 60 && rest[4] == 4);
            rest = &rest[4 + n..];
            count += 1;
        }
        assert_eq!(count, 2);
        let text = String::from_utf8_lossy(&answer);
        assert!(text.contains("OnFailedToEnterWorld") && text.contains("add_floater|FOUR|"));
        Ok(())
    }

    #[test]
    fn travel_waits_by_account_and_starts_once() {
        let mut journeys = Journeys::default();
        let who = |n| AccountId::new(n).unwrap();
        let to = || WorldId::parse("REEF").unwrap();
        journeys.begin(0, who(1), to(), 100).unwrap();
        assert_eq!(journeys.take(0), Some(to()));
        assert_eq!(journeys.take(0), None);
        // Another slot does not help, another player is free to go.
        assert!(journeys.begin(5, who(1), to(), 99 + TRAVEL_MS).is_err());
        assert_eq!(journeys.take(5), None);
        journeys.begin(5, who(2), to(), 200).unwrap();
        journeys.begin(0, who(1), to(), 100 + TRAVEL_MS).unwrap();
    }
}
