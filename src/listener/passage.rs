//! Doors and portals that lead somewhere, and the markers where one can arrive. What a door
//! knows belongs to its tile like the text of a sign.
use super::cards::{act, card, View};
use super::signs::{Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Input, Tone, Values};
use crate::permissions::WorldAction;
use crate::text::TextRules;

/// Shown on a door instead of its destination.
pub(super) const NAME: TextRules = TextRules::line(0, 32);
/// A world and an ID of at most 24 letters each, with a colon between them.
pub(super) const TARGET: TextRules = TextRules::line(0, 49);
pub(super) const ID: TextRules = TextRules::line(0, 24);

/// Asks for a password before it opens.
pub(super) const PASSWORD: u32 = 762;
/// Asks which of several ways to take.
pub(super) const GATEWAY: u32 = 1682;
/// Ways of a gateway.
pub(super) const WAYS: usize = 5;
pub(super) const STORY: TextRules = TextRules::line(0, 200);
/// Wrong passwords in a row before a player has to wait.
const GUESSES: u8 = 5;
const PAUSE: u64 = 60_000;

/// Letters in any case are the same. The salt keeps equal passwords from looking equal.
fn scramble(salt: &str, password: &str) -> String {
    let text = format!("{salt}:{}", password.trim().to_ascii_uppercase());
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("{salt}:{hex}")
}

/// Wrong passwords of each player, and when the last one was.
#[derive(Debug, Default)]
pub(super) struct Guesses(std::collections::BTreeMap<AccountId, (u8, u64)>);
impl Guesses {
    fn may(&mut self, account: AccountId, now: u64) -> ComfortResult<()> {
        self.0.retain(|_, (_, at)| now.saturating_sub(*at) < PAUSE);
        match self.0.get(&account).is_some_and(|g| g.0 >= GUESSES) {
            true => Err(ComfortError::rate_limited(
                "Too many wrong passwords. Wait a minute.",
            )),
            false => Ok(()),
        }
    }
    fn wrong(&mut self, account: AccountId, now: u64) {
        let guess = self.0.entry(account).or_default();
        *guess = (guess.0.saturating_add(1), now);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Passage {
    pub name: String,
    /// `WORLD`, `WORLD:ID`, `:ID` for a door in the same world, or nothing.
    pub to: String,
    pub id: String,
    /// Only for those who may build here.
    pub closed: bool,
    /// Of a password door, scrambled. Nobody can read it, and nothing means that none was set.
    pub password: String,
    /// What a gateway tells, and its ways with a label and a destination each.
    pub story: String,
    pub ways: Vec<(String, String)>,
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
            ..Self::default()
        }
    }
    pub fn lock_with(&mut self, password: &str) -> ComfortResult<()> {
        let password = password.trim();
        if password.is_empty() {
            return Ok(());
        }
        ID.check(password)?;
        if !is_id(password) {
            return Err(ComfortError::validation(
                "A password has up to 24 letters and digits.",
            ));
        }
        let mut salt = [0; 8];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut salt)
            .map_err(|_| ComfortError::internal("no random numbers"))?;
        let salt: String = salt.iter().map(|b| format!("{b:02x}")).collect();
        self.password = scramble(&salt, password);
        Ok(())
    }
    fn opens_with(&self, password: &str) -> bool {
        let salt = self.password.split_once(':').map(|p| p.0);
        salt.is_some_and(|salt| scramble(salt, password) == self.password)
    }
    /// Ways without a destination are left out, and those without a label show it.
    pub fn with_ways(mut self, story: &str, ways: Vec<(String, String)>) -> Self {
        self.story = story.trim().into();
        let ways = ways
            .into_iter()
            .map(|(label, to)| (label.trim().to_owned(), to.trim().to_ascii_uppercase()));
        self.ways = ways.filter(|(_, to)| !to.is_empty()).collect();
        self
    }
    pub fn check(&self) -> ComfortResult<()> {
        NAME.check(&self.name)?;
        TARGET.check(&self.to)?;
        Target::read(&self.to)?;
        STORY.check(&self.story)?;
        for (label, to) in &self.ways {
            NAME.check(label)?;
            TARGET.check(to)?;
            Target::read(to)?;
        }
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

fn asks(name: &str) -> ComfortResult<Dialog> {
    let title = if name.is_empty() {
        "Password Door"
    } else {
        name
    };
    card("card.password", title, PASSWORD)?
        .text("The door requires a password.")
        .field(Input::text("password", "Password", ID))
        .push_button(Button::new("enter", "OK", ButtonKind::Submit).by_default())
        .close_button("Cancel")
        .build()
}
fn choices(door: &Passage) -> ComfortResult<Dialog> {
    let title = match door.name.as_str() {
        "" => "Gateway",
        name => name,
    };
    let mut new = card("card.gateway", title, GATEWAY)?;
    if !door.story.is_empty() {
        new = new.text(door.story.clone());
    }
    for (n, (label, to)) in door.ways.iter().enumerate() {
        // Without a label it says the world, but never the ID.
        let label = match label.as_str() {
            "" => Passage::new("", to, "", false).label(),
            label => label.to_owned(),
        };
        let label = match label.as_str() {
            "" => format!("Way {}", n + 1),
            label => label.to_owned(),
        };
        new = new.push_button(act(&format!("way.{n}"), &label, Tone::Primary));
    }
    new.close_button("Stay here").build()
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
        let place = Sign {
            world: here.clone(),
            place: (x, y),
            raw,
        };
        if raw == PASSWORD {
            let builds = self.ledger.may(account, &here, build, (x, y)).await;
            if door.password.is_empty() && builds.is_err() {
                return Some(Ok(refused(
                    "This door has no password yet, so it stays shut.",
                )));
            }
            if builds.is_err() {
                self.show_card(slot, asks(&door.name), View::Password(place));
                let [thaw, zoom] = &release;
                return Some(Ok(crate::logon::ordered_packets(&[thaw, zoom]).into()));
            }
        }
        if raw == GATEWAY {
            if door.ways.is_empty() {
                return Some(Ok(refused("This gateway leads nowhere yet.")));
            }
            let dialog = choices(&door);
            self.show_card(slot, dialog, View::Gateway(place, door.ways));
            let [thaw, zoom] = &release;
            return Some(Ok(crate::logon::ordered_packets(&[thaw, zoom]).into()));
        }
        Some(self.go(store, state, slot, account, &door.to, tick).await)
    }

    /// The answer to the question of a password door, or of a gateway. All that was true when it
    /// was asked is checked again.
    pub(super) async fn answer_door(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, ways): (Sign, Option<Vec<(String, String)>>),
        (action, values): (&str, &Values),
    ) -> ComfortResult<Arc<[u8]>> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        self.near(state, slot, &place)?;
        let tile = self.ledger.tile(&place.world, place.place).await;
        let words = self.ledger.words(&place.world, place.place).await;
        let (Some(tile), Some(Words::Passage(door))) = (tile, words) else {
            return refuse("The door is gone.");
        };
        if tile.fg_raw != place.raw {
            return refuse("The door is gone.");
        }
        let build = WorldAction::ModifyObjects;
        let builds = self.ledger.may(account, &place.world, build, place.place);
        let stranger = builds.await.is_err();
        if door.closed && stranger {
            return refuse("The door is locked.");
        }
        let to = match ways {
            None => {
                let now = ledger::now_ms();
                self.hub.guesses.may(account, now)?;
                if !door.opens_with(values.text("password").unwrap_or("")) {
                    self.hub.guesses.wrong(account, now);
                    return refuse("Wrong password!");
                }
                door.to
            }
            Some(shown) => {
                let n = action.strip_prefix("way.").and_then(|n| n.parse().ok());
                let way = n.and_then(|n: usize| shown.get(n));
                match way {
                    Some(way) if door.ways.contains(way) => way.1.clone(),
                    Some(_) => return refuse("The gateway changed. Look again."),
                    None => return Ok(Arc::from([])),
                }
            }
        };
        let tick = self.tick;
        self.go(store, state, slot, account, &to, tick).await
    }

    /// Takes a player to a destination, from wherever they are.
    async fn go(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        to: &str,
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        let missing = || ComfortError::not_found("player");
        let (player, here) = self.here(state, slot).ok_or_else(missing)?;
        let release = crate::logon::release(player.get() as u32);
        let refused = |text: &str| -> Arc<[u8]> {
            let [thaw, zoom] = &release;
            crate::logon::ordered_packets(&[&crate::logon::overlay(text), thaw, zoom]).into()
        };
        let target = match Target::read(to) {
            Ok(target) => target,
            Err(e) => return Ok(refused(e.message())),
        };
        let Some(to) = target.world.filter(|w| *w != here) else {
            let arrived = self.come_out(state, slot, target.id.as_deref(), tick).await;
            return arrived.map(|packet| match packet {
                Some(packet) => {
                    self.show(state, &here, &packet);
                    crate::logon::ordered_packets(&[&release[0], &release[1]]).into()
                }
                None => refused("Nothing is behind this door."),
            });
        };
        let now = ledger::now_ms();
        let free = match self.may_visit(state, &to, account).await {
            Ok(()) => self.journeys.pass(account, now),
            Err(e) => Err(e),
        };
        if let Err(e) = free {
            return Ok(refused(e.message()));
        }
        let answer = self.travel(store, state, slot, to.clone(), tick).await?;
        // Only somebody who got in learns whether the ID is there.
        let inside = self.here(state, slot).is_some_and(|(_, w)| w == to);
        if !inside || target.id.is_none() {
            return Ok(answer);
        }
        let arrived = self.come_out(state, slot, target.id.as_deref(), tick).await;
        arrived.map(|packet| match packet {
            Some(packet) => crate::logon::followed(&answer, &packet).into(),
            None => answer,
        })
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
    fn a_password_opens_in_any_case_and_cannot_be_read() {
        let mut door = Passage::new("", "cove", "", false);
        assert!(!door.opens_with("") && door.lock_with("").is_ok() && door.password.is_empty());
        assert!(door.lock_with("two words").is_err() && door.lock_with(&"x".repeat(25)).is_err());
        door.lock_with(" Sesame1 ").unwrap();
        assert!(door.opens_with("sesame1") && door.opens_with("SESAME1"));
        assert!(!door.opens_with("sesame") && !door.opens_with(""));
        let stored = format!("{:?}", Words::Passage(door.clone()).detail()).to_lowercase();
        assert!(!stored.contains("sesame"));
        let mut same = door.clone();
        same.lock_with("sesame1").unwrap();
        assert_ne!(same.password, door.password);
        let who = AccountId::new(1).unwrap();
        let mut guesses = Guesses::default();
        for n in 0..u64::from(GUESSES) {
            assert!(guesses.may(who, n).is_ok());
            guesses.wrong(who, n);
        }
        assert!(guesses.may(who, 10).is_err());
        assert!(guesses.may(AccountId::new(2).unwrap(), 10).is_ok());
        assert!(guesses.may(who, PAUSE + 10).is_ok());
    }

    #[test]
    fn a_gateway_keeps_its_ways_and_hides_their_ids() {
        let way = |label: &str, to: &str| (label.to_owned(), to.to_owned());
        let ways = vec![
            way("Up", ":up"),
            way("lost", " "),
            way("", "cove:secret"),
            way("", ":x"),
        ];
        let door = Passage::new("Tower", "", "gate", false).with_ways(" Choose. ", ways);
        assert_eq!(door.ways.len(), 3);
        door.check().unwrap();
        let words = Words::Passage(door.clone());
        assert_eq!(Words::read(&words.detail()), Some(words));
        let dialog = choices(&door).unwrap();
        use crate::dialogs::render::{NativeRenderer, Renderer};
        let shown = NativeRenderer.render(&dialog, "t").unwrap();
        for text in ["Tower", "Choose.", "|way.0|`2Up``|", "COVE...", "Way 3"] {
            assert!(shown.contains(text), "{text}: {shown}");
        }
        assert!(!shown.contains("SECRET"));
        let bad = Passage::default().with_ways("", vec![way("", "two words")]);
        assert!(bad.check().is_err());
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
