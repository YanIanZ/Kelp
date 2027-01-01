//! Signs, and the questions for signs and doors. What is written on one belongs to its tile, so
//! it is stored with the world and gone with the sign. Clients show it by themselves to whoever stands in front.
use super::boards::Board;
use super::cards::{card, View};
use super::cases::{Case, Form};
use super::dice::{self, Dice};
use super::forging::Forge;
use super::kitchen::Oven;
use super::lockers::Locker;
use super::locks;
use super::passage::{self, Passage};
use super::pets::{Cage, Trainer};
use super::sewing::Sewing;
use super::sky::{self, Sky};
use super::steam::Steam;
use super::synth::Tank;
use super::vending::Vend;
use super::worms::Worm;
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, Input};
use crate::text::{RichText, TextColor, TextRules};
use crate::worlds::{Area, TileDetail};

/// Bytes behind a tile that clients need to draw it, after the flag that announces them.
pub(crate) type Attachment = (u32, Vec<u8>);
/// Everything of this kind in a world that is being entered.
pub(crate) type Attachments = std::collections::BTreeMap<(u32, u32), Attachment>;
/// Flag of a tile with a sign or a door.
const WRITTEN: u32 = 0x0001_0000;
/// Flag of a switch that is on. No bytes follow it.
const ON: u32 = 0x0040_0000;
/// What an editor of clients takes, and Wureta allows.
pub(super) const RULES: TextRules = TextRules::line(0, 128);

/// What a sign, a door or a marker knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Words {
    Sign(String),
    Passage(Passage),
    /// A switch that is on, or a gate that is open.
    Switch(bool),
    Board(Board),
    Dice(Dice),
    /// Something with goods in it. Their container is named beside it.
    Case(Case),
    /// The same for a vending machine.
    Vend(Vend),
    /// The same for a storage box, which only its container knows the goods of.
    Locker(Locker),
    Oven(Oven),
    Sky(Sky),
    Lock(Area),
    Sewing(Sewing),
    Tank(Tank),
    Forge(Forge),
    Worm(Worm),
    /// The same as for goods. The items are what the pet is made of.
    Cage(Cage),
    Trainer(Trainer),
    Steam(Steam),
}
impl Words {
    /// Of a block that was just placed.
    pub fn blank(raw: u32) -> Option<Self> {
        Self::of(blocks::find(raw)?.kind, raw)
    }
    pub fn of(kind: blocks::Kind, raw: u32) -> Option<Self> {
        match kind {
            blocks::Kind::Sign => Some(Self::Sign(String::new())),
            blocks::Kind::Door | blocks::Kind::Marker => Some(Self::Passage(Passage::default())),
            blocks::Kind::Board => Some(Self::Board(Board::new(false))),
            blocks::Kind::Mailbox | blocks::Kind::SolidMailbox => {
                Some(Self::Board(Board::new(true)))
            }
            blocks::Kind::Dice => Some(Self::Dice(Dice::new(raw == dice::ROSHAMBO))),
            blocks::Kind::Case(form) => Some(Self::Case(Case::new(form))),
            blocks::Kind::Vending => Some(Self::Vend(Vend::default())),
            blocks::Kind::Locker => Some(Self::Locker(Locker::default())),
            blocks::Kind::Oven => Some(Self::Oven(Oven::default())),
            blocks::Kind::Sewing => Some(Self::Sewing(Sewing::default())),
            blocks::Kind::Tank => Some(Self::Tank(Tank::default())),
            blocks::Kind::Forge => Some(Self::Forge(Forge::default())),
            blocks::Kind::Worm => Some(Self::Worm(Worm::new(ledger::now_ms()))),
            blocks::Kind::Cage => Some(Self::Cage(Cage::default())),
            blocks::Kind::Trainer => Some(Self::Trainer(Trainer::new(ledger::now_ms()))),
            blocks::Kind::Sky(form) => Some(Self::Sky(Sky::new(form))),
            blocks::Kind::Steam(role) => Some(Self::Steam(Steam::new(role))),
            kind if kind.switches() => Some(Self::Switch(false)),
            _ => None,
        }
    }
    pub fn check(&self) -> ComfortResult<()> {
        match self {
            Self::Sign(text) => RULES.check(text),
            Self::Passage(door) => door.check(),
            // Each change of a board or a dice was checked when it was made.
            Self::Switch(_)
            | Self::Board(_)
            | Self::Dice(_)
            | Self::Case(_)
            | Self::Vend(_)
            | Self::Locker(_)
            | Self::Oven(_)
            | Self::Sky(_)
            | Self::Lock(_)
            | Self::Sewing(_)
            | Self::Tank(_)
            | Self::Forge(_)
            | Self::Worm(_)
            | Self::Cage(_)
            | Self::Trainer(_)
            | Self::Steam(_) => Ok(()),
        }
    }
    pub fn detail(&self) -> TileDetail {
        let (label, data) = match self {
            Self::Switch(on) => {
                let state = if *on { "on" } else { "off" };
                return TileDetail {
                    data: [("switch".to_owned(), state.to_owned())].into(),
                    ..TileDetail::default()
                };
            }
            Self::Steam(steam) => {
                let all = serde_json::to_string(steam).unwrap_or_default();
                return TileDetail {
                    data: [("steam".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Board(board) => {
                let all = serde_json::to_string(board).unwrap_or_default();
                return TileDetail {
                    data: [("board".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Dice(dice) => {
                let all = serde_json::to_string(dice).unwrap_or_default();
                return TileDetail {
                    data: [("dice".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Case(case) => {
                let all = serde_json::to_string(case).unwrap_or_default();
                return TileDetail {
                    data: [("case".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Vend(vend) => {
                let all = serde_json::to_string(vend).unwrap_or_default();
                return TileDetail {
                    data: [("vend".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Locker(locker) => {
                let all = serde_json::to_string(locker).unwrap_or_default();
                return TileDetail {
                    data: [("locker".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Oven(oven) => {
                let all = serde_json::to_string(oven).unwrap_or_default();
                return TileDetail {
                    data: [("oven".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Sewing(sewing) => {
                let all = serde_json::to_string(sewing).unwrap_or_default();
                return TileDetail {
                    data: [("sewing".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Tank(tank) => {
                let all = serde_json::to_string(tank).unwrap_or_default();
                return TileDetail {
                    data: [("tank".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Forge(forge) => {
                let all = serde_json::to_string(forge).unwrap_or_default();
                return TileDetail {
                    data: [("forge".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Worm(worm) => {
                let all = serde_json::to_string(worm).unwrap_or_default();
                return TileDetail {
                    data: [("worm".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Cage(cage) => {
                let all = serde_json::to_string(cage).unwrap_or_default();
                return TileDetail {
                    data: [("cage".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Trainer(trainer) => {
                let all = serde_json::to_string(trainer).unwrap_or_default();
                return TileDetail {
                    data: [("trainer".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Lock(area) => {
                return TileDetail {
                    area: Some(Box::new(area.clone())),
                    ..TileDetail::default()
                };
            }
            Self::Sky(sky) => {
                let all = serde_json::to_string(sky).unwrap_or_default();
                return TileDetail {
                    data: [("sky".to_owned(), all)].into(),
                    ..TileDetail::default()
                };
            }
            Self::Sign(text) => (text, Default::default()),
            Self::Passage(door) => {
                let closed = if door.closed { "closed" } else { "open" };
                let ways = match door.ways.is_empty() {
                    true => String::new(),
                    false => serde_json::to_string(&door.ways).unwrap_or_default(),
                };
                let rows = [
                    ("door", closed),
                    ("to", &door.to),
                    ("id", &door.id),
                    ("password", &door.password),
                    ("story", &door.story),
                    ("ways", &ways),
                ];
                let rows = rows.into_iter().filter(|(_, v)| !v.is_empty());
                let data = rows.map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
                (&door.name, data)
            }
        };
        TileDetail {
            label: Some(label.clone()),
            data,
            ..TileDetail::default()
        }
    }
    pub fn read(detail: &TileDetail) -> Option<Self> {
        if let Some(area) = &detail.area {
            return Some(Self::Lock((**area).clone()));
        }
        if let Some(state) = detail.data.get("switch") {
            return Some(Self::Switch(state == "on"));
        }
        if let Some(all) = detail.data.get("steam") {
            return serde_json::from_str(all).ok().map(Self::Steam);
        }
        if let Some(all) = detail.data.get("board") {
            return serde_json::from_str(all).ok().map(Self::Board);
        }
        if let Some(all) = detail.data.get("dice") {
            return serde_json::from_str(all).ok().map(Self::Dice);
        }
        if let Some(all) = detail.data.get("case") {
            let mut case: Case = serde_json::from_str(all).ok()?;
            // Without a container there are no goods. Copies of worlds come without them.
            if detail.container.is_none() {
                case.things.clear();
            }
            return Some(Self::Case(case));
        }
        if let Some(all) = detail.data.get("vend") {
            let mut vend: Vend = serde_json::from_str(all).ok()?;
            if detail.container.is_none() {
                (vend.stock, vend.kept) = (0, 0);
            }
            return Some(Self::Vend(vend));
        }
        if let Some(all) = detail.data.get("locker") {
            let mut locker: Locker = serde_json::from_str(all).ok()?;
            locker.full = detail.container.is_some();
            return Some(Self::Locker(locker));
        }
        if let Some(all) = detail.data.get("oven") {
            return serde_json::from_str(all).ok().map(Self::Oven);
        }
        if let Some(all) = detail.data.get("sewing") {
            return serde_json::from_str(all).ok().map(Self::Sewing);
        }
        if let Some(all) = detail.data.get("tank") {
            return serde_json::from_str(all).ok().map(Self::Tank);
        }
        if let Some(all) = detail.data.get("forge") {
            return serde_json::from_str(all).ok().map(Self::Forge);
        }
        if let Some(all) = detail.data.get("worm") {
            return serde_json::from_str(all).ok().map(Self::Worm);
        }
        if let Some(all) = detail.data.get("cage") {
            let cage: Cage = serde_json::from_str(all).ok()?;
            // The pet is in the container.
            let there = detail.container.is_some();
            return Some(Self::Cage(if there { cage } else { Cage::default() }));
        }
        if let Some(all) = detail.data.get("trainer") {
            return serde_json::from_str(all).ok().map(Self::Trainer);
        }
        if let Some(all) = detail.data.get("sky") {
            return serde_json::from_str(all).ok().map(Self::Sky);
        }
        let label = detail.label.clone()?;
        let Some(state) = detail.data.get("door") else {
            return Some(Self::Sign(label));
        };
        let get = |key: &str| detail.data.get(key).cloned().unwrap_or_default();
        Some(Self::Passage(Passage {
            name: label,
            to: get("to"),
            id: get("id"),
            closed: state == "closed",
            password: get("password"),
            story: get("story"),
            ways: serde_json::from_str(&get("ways")).unwrap_or_default(),
        }))
    }
    /// What a punch makes of a switch, a gate or a weather machine.
    pub fn turned(&self, now: u64) -> Option<Self> {
        match self {
            Self::Switch(on) => Some(Self::Switch(!on)),
            Self::Sky(sky) => Some(Self::Sky(sky.turned(now))),
            Self::Steam(steam) => steam.turned().map(Self::Steam),
            _ => None,
        }
    }
    pub fn is_on(&self) -> bool {
        match self {
            Self::Switch(on) => *on,
            Self::Sky(sky) => sky.on,
            Self::Steam(steam) => steam.on,
            _ => false,
        }
    }
    /// From the answer to [`question`].
    pub fn answered(raw: u32, sent: &crate::dialogs::Values) -> Option<ComfortResult<Self>> {
        let text = |name: &str| sent.text(name).unwrap_or("");
        Some(Ok(match blocks::find(raw)?.kind {
            blocks::Kind::Sign => Self::Sign(text("text").trim().to_owned()),
            blocks::Kind::Door => {
                let open = sent.toggle("open").unwrap_or(false);
                let mut door = Passage::new(text("name"), text("to"), text("id"), !open);
                if raw == passage::PASSWORD {
                    if let Err(e) = door.lock_with(text("password")) {
                        return Some(Err(e));
                    }
                }
                if raw == passage::GATEWAY {
                    let way = |n: usize| {
                        let get = |name| text(&format!("{name}{n}")).to_owned();
                        (get("label"), get("way"))
                    };
                    let ways = (1..=passage::WAYS).map(way).collect();
                    door = door.with_ways(text("story"), ways);
                }
                Self::Passage(door)
            }
            blocks::Kind::Sky(form) => match Sky::answered(form, sent) {
                Ok(sky) => Self::Sky(sky),
                Err(e) => return Some(Err(e)),
            },
            blocks::Kind::Marker => Self::Passage(Passage::new("", "", text("id"), false)),
            _ => return None,
        }))
    }
}

/// A sign that somebody may write on.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sign {
    pub world: WorldId,
    pub place: (u32, u32),
    pub raw: u32,
}

pub(super) fn attachment(raw: u32, words: &Words) -> Attachment {
    match words {
        Words::Sign(text) => sign(text),
        // Clients always wait for the text of these, even though it is empty.
        Words::Board(board) => {
            let (flag, bytes) = sign("");
            let filled = board.mail && !board.posts.is_empty();
            (flag | if filled { ON } else { 0 }, bytes)
        }
        Words::Case(case) if case.form == Form::Gifts => {
            let (flag, bytes) = sign("");
            let filled = !case.things.is_empty();
            (flag | if filled { ON } else { 0 }, bytes)
        }
        Words::Case(case) if case.form == Form::Mannequin => {
            let text = case.text.as_bytes();
            let mut out = vec![14];
            out.extend((text.len() as u16).to_le_bytes());
            out.extend(text);
            // Nothing special, and white.
            out.push(0);
            out.extend(u32::MAX.to_le_bytes());
            out.extend(case.shown().flat_map(|raw| (raw as u16).to_le_bytes()));
            (WRITTEN, out)
        }
        Words::Case(case) => {
            let mut out = vec![if case.form == Form::Shelf { 43 } else { 23 }];
            out.extend(case.shown().flat_map(u32::to_le_bytes));
            (WRITTEN, out)
        }
        Words::Vend(vend) => {
            let (raw, price) = vend.shown();
            let mut out = vec![24];
            out.extend(raw.to_le_bytes());
            out.extend(price.to_le_bytes());
            (WRITTEN | if raw != 0 { ON } else { 0 }, out)
        }
        // The vault has only its number. The others have a text, which is empty like in a new box.
        Words::Locker(_) if raw == super::lockers::VAULT => (WRITTEN, vec![74]),
        Words::Locker(_) => (WRITTEN, vec![54, 0, 0]),
        // A number, an empty list, and two more numbers that nobody has explained.
        Words::Oven(_) => {
            let mut out = vec![55];
            out.resize(1 + 4 + 4 + 4 + 8, 0);
            (WRITTEN, out)
        }
        Words::Lock(area) => locks::attachment(raw, area),
        Words::Sewing(sewing) => (WRITTEN, sewing.bytes()),
        Words::Tank(tank) => (WRITTEN, tank.bytes()),
        Words::Forge(forge) => (WRITTEN, forge.bytes(ledger::now_ms())),
        Words::Worm(worm) => (WRITTEN, worm.bytes(ledger::now_ms())),
        Words::Cage(cage) => (WRITTEN, cage.bytes()),
        Words::Trainer(trainer) => (WRITTEN, trainer.bytes()),
        Words::Dice(dice) => (WRITTEN, vec![8, dice.face()]),
        // Clients hear of the weather in a packet of its own.
        Words::Switch(_) if sky::carries_bytes(raw) => (WRITTEN, vec![40, 0, 0, 0, 0]),
        Words::Switch(_) if blocks::weather(raw).is_some() => (0, Vec::new()),
        Words::Sky(sky) => match sky::form(raw) {
            Some(form) => (WRITTEN | if sky.on { ON } else { 0 }, sky.bytes(form)),
            None => (0, Vec::new()),
        },
        Words::Switch(on) => (if *on { ON } else { 0 }, Vec::new()),
        Words::Steam(steam) => {
            let on = steam.is_on(ledger::now_ms());
            (if on { ON } else { 0 }, Vec::new())
        }
        // Clients take a marker for a sign. Its ID is only for those who may build.
        Words::Passage(_) if blocks::find(raw).is_some_and(|b| b.kind == blocks::Kind::Marker) => {
            sign("")
        }
        Words::Passage(door) => {
            let label = door.label();
            let mut out = vec![1];
            out.extend((label.len() as u16).to_le_bytes());
            out.extend(label.as_bytes());
            out.push(if door.closed { 8 } else { 0 });
            (WRITTEN, out)
        }
    }
}
fn sign(text: &str) -> Attachment {
    let length = u16::try_from(text.len()).unwrap_or(0);
    let text = &text.as_bytes()[..length.into()];
    let mut out = vec![2];
    out.extend(length.to_le_bytes());
    out.extend(text);
    out.extend(u32::MAX.to_le_bytes());
    (WRITTEN, out)
}

fn format_of_ways() -> RichText {
    RichText::new("Enter a Destination in this format: ").colored("WORLDNAME:ID", TextColor::Green)
}

fn question(raw: u32, words: &Words) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Sign".into());
    let card = card("card.sign", &format!("Edit {name}"), raw)?;
    let id = |text: &str, door: &Passage| {
        Input::text("id", text.to_owned(), passage::ID).with_text(door.id.clone())
    };
    let card = match words {
        Words::Sky(sky) => match sky::form(raw) {
            Some(form) => sky.fields(form, card),
            None => return Err(ComfortError::validation("nothing to set here")),
        },
        Words::Sign(text) => card.field(
            Input::text("text", "What would you like to write on this sign?", RULES)
                .with_text(text.clone()),
        ),
        Words::Passage(door)
            if blocks::find(raw).is_some_and(|b| b.kind == blocks::Kind::Marker) =>
        {
            card.text("Enter an ID. You can use this as a destination for Doors.")
                .field(id("ID", door))
        }
        Words::Passage(door) if raw == passage::GATEWAY => {
            let field = |name: String, label: String, rules, text: &str| {
                Input::text(&name, label, rules).with_text(text.to_owned())
            };
            let story = field("story".into(), "Story".into(), passage::STORY, &door.story);
            let mut card = card
                .field(Input::text("name", "Name", passage::NAME).with_text(door.name.clone()))
                .field(story)
                .text("Up to five ways. Each leads to WORLD, WORLD:ID or :ID for a door in this world.");
            for n in 1..=passage::WAYS {
                let empty = Default::default();
                let (label, to) = door.ways.get(n - 1).unwrap_or(&empty);
                let named = format!("Button {n}");
                let leads = format!("Leads to {n}");
                card = card
                    .field(field(format!("label{n}"), named, passage::NAME, label))
                    .field(field(format!("way{n}"), leads, passage::TARGET, to));
            }
            card.field(id("ID of this door", door)).toggle(
                "open",
                "Everyone may use it",
                !door.closed,
            )
        }
        Words::Passage(door) if raw == passage::PASSWORD => {
            let set = match door.password.is_empty() {
                true => "It has no password yet, so it stays shut for others.",
                false => "It has a password. Leave the field empty to keep it.",
            };
            card.field(Input::text("name", "Name", passage::NAME).with_text(door.name.clone()))
                .field(Input::text("to", "Destination", passage::TARGET).with_text(door.to.clone()))
                .text(format_of_ways())
                .field(Input::text("password", "New password", passage::ID))
                .text(set)
                .field(id("ID of this door", door))
                .toggle(
                    "open",
                    "Everyone who knows the password may use it",
                    !door.closed,
                )
        }
        Words::Passage(door) => card
            .field(Input::text("name", "Name", passage::NAME).with_text(door.name.clone()))
            .field(Input::text("to", "Destination", passage::TARGET).with_text(door.to.clone()))
            .text(format_of_ways())
            .text("Leave WORLDNAME blank (:ID) to go to the door with ID in this world.")
            .field(id("ID", door))
            .text("Set a unique ID to target this door as a Destination from another!")
            .toggle("open", "Is open to public", !door.closed),
        // A punch is enough for a switch, and the others have pages of their own.
        Words::Switch(_)
        | Words::Steam(_)
        | Words::Lock(_)
        | Words::Sewing(_)
        | Words::Tank(_)
        | Words::Forge(_)
        | Words::Worm(_)
        | Words::Cage(_)
        | Words::Trainer(_)
        | Words::Board(_)
        | Words::Dice(_)
        | Words::Case(_)
        | Words::Vend(_)
        | Words::Locker(_)
        | Words::Oven(_) => return Err(ComfortError::validation("nothing to write here")),
    };
    card.push_button(Button::new("write", "OK", ButtonKind::Submit).by_default())
        .close_button("Cancel")
        .build()
}

impl Connections {
    pub(super) fn ask_to_write(&mut self, slot: usize, sign: Sign, words: &Words) {
        let dialog = question(sign.raw, words);
        self.show_card(slot, dialog, View::Sign(sign));
    }

    /// Writes on a sign. All that was true when the question was opened is checked again.
    pub(super) async fn write(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        sign: Sign,
        words: &Words,
    ) -> ComfortResult<()> {
        let away = || ComfortError::conflict("You are too far away.");
        let (player, world) = self.here(state, slot).ok_or_else(away)?;
        let (x, y) = sign.place;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        if world != sign.world || !building::within_reach(body, x, y) {
            return Err(away());
        }
        let now = ledger::now_ms();
        self.hub.may_write(account, now)?;
        // It may have been turned while the page was open.
        let mut merged = None;
        if let Words::Sky(asked) = words {
            if let Some(Words::Sky(old)) = self.ledger.words(&world, sign.place).await {
                merged = Some(Words::Sky(old.with_settings_of(asked, now)));
            }
        }
        let words = merged.as_ref().unwrap_or(words);
        let written = self
            .ledger
            .write_later(account, &world, (sign.place, sign.raw), words);
        let Some((cell, ticket)) = written.await? else {
            return Ok(());
        };
        self.unconfirmed.push(tools::Unconfirmed {
            ticket,
            account,
            change: tools::Change::Tile {
                world,
                place: sign.place,
                frame: tools::tile_frame(x, y, cell, Some(&attachment(sign.raw, words))),
                experience: 0,
                seen: Vec::new(),
            },
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    #[test]
    fn clients_get_the_length_the_text_and_an_end() {
        let written = |text: &str| attachment(20, &Words::Sign(text.into()));
        let (flag, bytes) = written("Hé");
        assert_eq!((flag, &bytes[..3]), (0x1_0000, &[2, 3, 0][..]));
        assert_eq!(bytes[3..], *b"H\xc3\xa9\xff\xff\xff\xff");
        let long = "x".repeat(128);
        let frame = tools::tile_frame(1, 2, TileCell::AIR, Some(&written(&long)));
        assert_eq!(frame.len(), 68 + 1 + 2 + 128 + 4);
        assert_eq!(tools::tile_frame(1, 2, TileCell::AIR, None).len(), 117);
        assert!(question(20, &Words::Sign("a|b".into())).is_ok());
    }

    #[test]
    fn doors_are_stored_and_shown_with_their_state() {
        let mut door = Passage::new("", "cove:a1", "b2", true);
        for closed in [true, false] {
            door.closed = closed;
            let words = Words::Passage(door.clone());
            assert_eq!(Words::read(&words.detail()), Some(words.clone()));
            let (flag, bytes) = attachment(12, &words);
            assert_eq!((flag, bytes.len()), (WRITTEN, 1 + 2 + 7 + 1));
            assert_eq!(&bytes[..10], b"\x01\x07\x00COVE...");
            assert_eq!(bytes[10], if closed { 8 } else { 0 });
            let markup = NativeRenderer
                .render(&question(12, &words).unwrap(), "t")
                .unwrap();
            let shown = format!(
                "add_checkbox|open|Is open to public|{}\n",
                u8::from(!closed)
            );
            assert!(markup.contains(&shown), "{markup}");
        }
        let sign = Words::Sign(String::new());
        assert_eq!(Words::read(&sign.detail()), Some(sign));
        for (on, flag) in [(true, ON), (false, 0)] {
            let switch = Words::Switch(on);
            assert_eq!(attachment(696, &switch), (flag, Vec::new()));
            assert_eq!(Words::read(&switch.detail()), Some(switch));
        }
    }
}
