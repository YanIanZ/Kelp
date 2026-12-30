//! Weather machines with settings. A machine keeps when it was turned on, and the weather of
//! those that change by themselves follows from that, so nothing is stored when it changes.

use super::signs::{self, Words};
use super::*;
use crate::dialogs::{DialogBuilder, Input, Values};
use serde::{Deserialize, Serialize};

const CAVE: u16 = 14;
const DIRT: u16 = 2;
const MINUTE: u64 = 60_000;
/// Weather of the three ages of an epoch machine.
const AGES: [(&str, &str, u8); 3] = [
    ("ice", "Ice age", 38),
    ("volcano", "Volcano", 39),
    ("islands", "Floating islands", 40),
];
/// The brightest color of a heatwave has to be at least this bright.
const DARKEST: u8 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// Any color.
    Heat,
    /// Things that fall down.
    Stuff,
    /// A wall as the sky.
    Backdrop,
    /// Up to three ages, one after the other.
    Epoch,
    /// The plain machines of the same world, one after the other.
    Cycle,
}
use Form::*;

pub(super) fn form(raw: u32) -> Option<Form> {
    Some(match raw {
        3694 => Heat,
        3832 => Stuff,
        5000 => Backdrop,
        5958 => Epoch,
        10058 => Cycle,
        _ => return None,
    })
}
impl Form {
    /// What the item file calls it, on which the bytes for clients depend.
    pub fn action(self) -> u8 {
        match self {
            Heat | Backdrop => 81,
            Stuff | Epoch => 89,
            Cycle => 134,
        }
    }
    /// Its weather, for those that have only one.
    pub fn number(self) -> Option<u8> {
        match self {
            Heat => Some(28),
            Stuff => Some(29),
            Backdrop => Some(34),
            Epoch | Cycle => None,
        }
    }
}
/// Machines without settings for which clients read bytes all the same.
pub(super) fn carries_bytes(raw: u32) -> bool {
    matches!(raw, 4892 | 5654 | 5716 | 6854 | 15802)
}

/// What a machine knows. Each one uses the part that belongs to its [`Form`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Sky {
    pub on: bool,
    /// When it was turned on, or changed after that.
    pub since: u64,
    color: [u8; 3],
    item: u16,
    gravity: i16,
    spin: bool,
    invert: bool,
    ages: [bool; 3],
    minutes: u16,
}
impl Default for Sky {
    fn default() -> Self {
        Self {
            on: false,
            since: 0,
            color: [255, 128, 64],
            item: 0,
            gravity: 50,
            spin: false,
            invert: false,
            ages: [true, false, false],
            minutes: 10,
        }
    }
}

/// The weather of a world. Clients hear of it again whenever anything here is different.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Air {
    pub number: u8,
    pub since: u64,
    /// It becomes another one by itself.
    pub changes: bool,
}

impl Sky {
    pub fn new(form: Form) -> Self {
        let item = match form {
            Stuff => DIRT,
            Backdrop => CAVE,
            _ => 0,
        };
        Self {
            item,
            ..Self::default()
        }
    }
    pub fn turned(&self, now: u64) -> Self {
        Self {
            on: !self.on,
            since: now,
            ..self.clone()
        }
    }
    /// The same settings as in a dialog, with everything else as it is now.
    pub fn with_settings_of(&self, asked: &Self, now: u64) -> Self {
        let kept = Self {
            on: self.on,
            since: self.since,
            ..asked.clone()
        };
        match kept.on && kept != *self {
            true => Self { since: now, ..kept },
            false => kept,
        }
    }
    /// `plain` are the weathers of the machines without settings in the same world.
    pub fn air(&self, form: Form, plain: &[u8], now: u64) -> Air {
        let ages = AGES.iter().zip(self.ages).filter(|(_, on)| *on);
        let ages: Vec<u8> = ages.map(|(age, _)| age.2).collect();
        let turns = match form {
            Epoch => &ages[..],
            Cycle => plain,
            _ => &[],
        };
        let period = u64::from(self.minutes.max(1)) * MINUTE;
        let round = now.saturating_sub(self.since) / period;
        let at = round.checked_rem(turns.len() as u64);
        let turn = at.and_then(|at| turns.get(at as usize));
        Air {
            number: form.number().or(turn.copied()).unwrap_or(0),
            since: self.since,
            changes: turns.len() > 1,
        }
    }

    /// The bytes that clients read behind the tile.
    pub fn bytes(&self, form: Form) -> Vec<u8> {
        let [r, g, b] = self.color;
        let item = u32::from(self.item).to_le_bytes();
        let mut out = vec![if form.action() == 81 { 40 } else { 49 }];
        match form {
            Heat => out.extend([0, r, g, b]),
            Backdrop => out.extend(item),
            Stuff => {
                out.extend(item);
                out.extend(i32::from(self.gravity).to_le_bytes());
                out.push(u8::from(self.spin) | u8::from(self.invert) << 1);
            }
            Epoch => out.resize(1 + 4 + 4 + 1, 0),
            // A number and an empty list.
            Cycle => out = [&[77][..], &[0; 8]].concat(),
        }
        out
    }

    pub fn fields(&self, form: Form, card: DialogBuilder) -> DialogBuilder {
        let named = blocks::name(self.item.into()).unwrap_or("Nothing".into());
        let picker =
            |prompt| Input::item("item", format!("Item: {named}"), self.item.into(), prompt);
        match form {
            Heat => {
                let [r, g, b] = self.color;
                let card = card.text("Red, green and blue make the color of your heat wave.");
                [
                    ("red", "Red", r),
                    ("green", "Green", g),
                    ("blue", "Blue", b),
                ]
                .into_iter()
                .fold(card, |card, (name, label, value)| {
                    card.number(name, label, value.into(), 0, 255)
                })
            }
            Backdrop => card
                .text("Any background block becomes the sky. You keep the block.")
                .field(picker("Select any Background Block")),
            Stuff => card
                .text("It rains the item that you choose. You keep the item.")
                .field(picker("Select any item to rain down"))
                .number("gravity", "Gravity", self.gravity.into(), -500, 500)
                .toggle("spin", "Spin items", self.spin)
                .toggle("invert", "Invert sky colors", self.invert),
            Epoch => {
                let card = card.text("Select your doom. Several take turns.");
                let ages = AGES.iter().zip(self.ages);
                ages.fold(card, |card, ((name, label, _), on)| {
                    card.toggle(name, label, on)
                })
                .number(
                    "minutes",
                    "Minutes for each",
                    self.minutes.into(),
                    1,
                    1440,
                )
            }
            Cycle => card
                .text("Goes through the weather machines without settings in this world.")
                .number("minutes", "Minutes for each", self.minutes.into(), 1, 1440),
        }
    }
    /// From the answer to [`Self::fields`].
    pub fn answered(form: Form, sent: &Values) -> ComfortResult<Self> {
        let wrong = |text: &str| ComfortError::validation(text);
        let number = |name: &str| sent.number(name).unwrap_or(0);
        let mut new = Self::new(form);
        match form {
            Heat => {
                new.color = ["red", "green", "blue"].map(|n| number(n).clamp(0, 255) as u8);
                if new.color.iter().all(|c| *c < DARKEST) {
                    return Err(wrong("Too dark. One of the colors must be 40 or more."));
                }
            }
            Backdrop | Stuff => {
                let raw = u32::try_from(number("item")).unwrap_or(0);
                let known = match form {
                    Backdrop => blocks::find(raw).is_some_and(|b| b.kind == blocks::Kind::Wall),
                    _ => blocks::exists(raw),
                };
                if !known {
                    return Err(wrong(match form {
                        Backdrop => "That's not a background!",
                        _ => "That can't rain down.",
                    }));
                }
                new.item = raw as u16;
                if form == Stuff {
                    new.gravity = number("gravity").clamp(-500, 500) as i16;
                    new.spin = sent.toggle("spin").unwrap_or(false);
                    new.invert = sent.toggle("invert").unwrap_or(false);
                }
            }
            Epoch | Cycle => {
                new.minutes = number("minutes").clamp(1, 1440) as u16;
                if form == Epoch {
                    new.ages = AGES.map(|(name, ..)| sent.toggle(name).unwrap_or(false));
                    if new.ages == [false; 3] {
                        return Err(wrong("Select at least one age."));
                    }
                }
            }
        }
        Ok(new)
    }
}

impl Connections {
    /// Tells everyone in a world about its weather, if it is another one than before.
    pub(super) async fn show_sky(&mut self, state: &EngineState, world: &WorldId, now: u64) {
        let air = self.ledger.sky(world, now).await;
        if self.skies.insert(world.clone(), air).unwrap_or_default() != air {
            self.show(state, world, &crate::logon::weather(air.number));
        }
    }
    /// Machines that change by themselves.
    pub(super) async fn turn_skies(&mut self, state: &EngineState, now: u64) {
        self.skies.retain(|w, _| state.worlds.contains_key(w));
        let changing = self.skies.iter().filter(|(_, air)| air.changes);
        for world in changing.map(|(w, _)| w.clone()).collect::<Vec<_>>() {
            self.show_sky(state, &world, now).await;
        }
    }
}

/// What clients have to draw anew when the machine in `place` is turned on: the others that were
/// on until now.
pub(super) async fn others(
    ledger: &ledger::Ledger,
    world: &WorldId,
    place: (u32, u32),
) -> Vec<((u32, u32), Vec<u8>)> {
    let mut out = Vec::new();
    for (at, words) in ledger.all_words(world).await {
        let Words::Sky(sky) = words else { continue };
        let cell = ledger.tile(world, at).await;
        if let Some(cell) = cell.filter(|_| at != place && sky.on) {
            let off = Words::Sky(sky.turned(0));
            let there = signs::attachment(cell.fg_raw, &off);
            out.push((at, tools::tile_frame(at.0, at.1, cell, Some(&there))));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_and_machines_take_turns_from_when_it_was_turned_on() {
        let sky = Sky {
            on: true,
            since: 5 * MINUTE,
            ages: [true, false, true],
            minutes: 2,
            ..Sky::default()
        };
        let at = |form, plain: &[u8], minute| sky.air(form, plain, minute * MINUTE).number;
        assert_eq!([5, 6, 7, 9].map(|m| at(Epoch, &[], m)), [38, 38, 40, 38]);
        assert_eq!(
            [5, 7, 9, 11].map(|m| at(Cycle, &[4, 2, 7], m)),
            [4, 2, 7, 4]
        );
        // Before it was turned on, which a clock set back can cause.
        assert_eq!(at(Cycle, &[4, 2], 0), 4);
        // Nothing to go through, or nothing to change to.
        assert_eq!(
            sky.air(Cycle, &[], 0),
            Air {
                since: sky.since,
                ..Air::default()
            }
        );
        assert!(!sky.air(Cycle, &[4], 0).changes && !sky.air(Heat, &[], 0).changes);
        assert_eq!(at(Heat, &[], 5), 28);
    }

    #[test]
    fn clients_get_the_bytes_of_the_settings() {
        let sky = Sky {
            color: [1, 2, 3],
            item: 300,
            gravity: -2,
            invert: true,
            ..Sky::default()
        };
        assert_eq!(sky.bytes(Heat), [40, 0, 1, 2, 3]);
        assert_eq!(sky.bytes(Backdrop), [40, 44, 1, 0, 0]);
        let falls = [49, 44, 1, 0, 0, 254, 255, 255, 255, 2];
        assert_eq!(sky.bytes(Stuff), falls);
        assert_eq!((sky.bytes(Epoch).len(), sky.bytes(Cycle).len()), (10, 9));
    }

    #[test]
    fn new_settings_keep_a_machine_on_and_count_from_now() {
        let old = Sky::new(Heat).turned(7);
        assert!(old.on && old.since == 7);
        let asked = Sky {
            color: [9, 99, 9],
            ..Sky::new(Heat)
        };
        let new = old.with_settings_of(&asked, 50);
        assert_eq!((new.on, new.since, new.color), (true, 50, asked.color));
        // The same again changes nothing.
        assert_eq!(new.with_settings_of(&asked, 60), new);
        let words = Words::Sky(new);
        assert_eq!(Words::read(&words.detail()), Some(words));
    }
}
