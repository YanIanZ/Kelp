//! Chemsynth. A processor and ten tanks to its right are a puzzle: every tank has a chemical and
//! wants another one, and five tools move and change them. Each tank knows both, so the puzzle
//! is stored with its tiles and clients draw it by themselves.
use super::cards::{act, card, item, View};
use super::signs::{self, Sign, Words};
use super::*;
use crate::dialogs::{Dialog, Tone};
use serde::{Deserialize, Serialize};

pub(super) const PROCESSOR: u16 = 4430;
pub(super) const TANK: u16 = 4432;
pub(super) const PRICE: u16 = 250;
/// What it makes.
pub(super) const SYNTHETIC: u16 = 4444;
pub(super) const TANKS: usize = 10;
/// Red, yellow, green, blue, pink, in the order of the catalyst.
pub(super) const CHEMICALS: [u16; 5] = [916, 924, 914, 920, 918];
/// How many of each somebody needs to begin. They are not used up.
pub(super) const NEEDED: u32 = 5;
/// Experience for a solved puzzle.
const SOLVED: u64 = 30;
/// Moves from the first row to the wanted one, and how many tanks have to differ at least.
const MOVES: usize = 4;
const LEAST: usize = 4;

const CENTRIFUGE: u16 = 4434;
const REPLICATOR: u16 = 4436;
const CATALYST: u16 = 4438;
const SOLVENT: u16 = 4440;
const STIRRER: u16 = 4442;
/// Tools, their price and what they do. They are not used up.
#[rustfmt::skip]
pub(super) const TOOLS: [(u16, u16, &str); 5] = [
    (CENTRIFUGE, 60, "turns the tanks on both sides around it"),
    (REPLICATOR, 60, "copies it to the right, the others move on"),
    (CATALYST, 60, "changes it and equal ones beside it: red, yellow, green, blue, pink"),
    (SOLVENT, 60, "removes it, the others move left, and a random one comes in"),
    (STIRRER, 60, "swaps the two tanks beside it"),
];
pub(super) fn is_tool(raw: u32) -> bool {
    TOOLS.iter().any(|t| u32::from(t.0) == raw)
}
/// What players only hold.
pub(super) fn goods() -> impl Iterator<Item = u16> {
    TOOLS.iter().map(|t| t.0).chain([SYNTHETIC])
}

/// The chemical in a tank and the one it should have. Both are zero while nothing goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Tank {
    pub now: u16,
    pub goal: u16,
}
impl Tank {
    /// Clients always read these behind a tank.
    pub fn bytes(self) -> Vec<u8> {
        let mut out = vec![53];
        out.extend(u32::from(self.now).to_le_bytes());
        out.extend(u32::from(self.goal).to_le_bytes());
        out
    }
}

/// What somebody does with a processor or a tank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Start,
    Stop,
    /// A tool on the tank with this number, counted from zero.
    Use(u16),
}

/// Numbers in [`CHEMICALS`].
type Row = [u8; TANKS];

/// Uses a tool. `fresh` is the chemical that a solvent lets in.
fn apply(tool: u16, row: &mut Row, at: usize, fresh: u8) {
    match tool {
        SOLVENT => {
            row.copy_within(at + 1.., at);
            row[TANKS - 1] = fresh;
        }
        CATALYST => {
            let old = row[at];
            let first = row[..at].iter().rposition(|c| *c != old);
            let last = row[at..].iter().position(|c| *c != old);
            let equal = first.map_or(0, |n| n + 1)..last.map_or(TANKS, |n| at + n);
            row[equal].fill((old + 1) % CHEMICALS.len() as u8);
        }
        STIRRER if (1..TANKS - 1).contains(&at) => row.swap(at - 1, at + 1),
        REPLICATOR if at + 1 < TANKS => row.copy_within(at..TANKS - 1, at + 1),
        CENTRIFUGE => {
            let reach = at.min(TANKS - 1 - at);
            row[at - reach..=at + reach].reverse();
        }
        _ => {}
    }
}

/// A new puzzle. What it wants is reached by a few moves without the solvent, so it can be solved.
pub(super) fn puzzle(mut below: impl FnMut(u64) -> u64) -> [Tank; TANKS] {
    loop {
        let row: Row = std::array::from_fn(|_| below(CHEMICALS.len() as u64) as u8);
        let mut goal = row;
        for _ in 0..MOVES {
            let tools = [CENTRIFUGE, REPLICATOR, CATALYST, STIRRER];
            let tool = tools[below(tools.len() as u64) as usize];
            apply(tool, &mut goal, below(TANKS as u64) as usize, 0);
        }
        if row.iter().zip(goal).filter(|(a, b)| **a != *b).count() >= LEAST {
            return std::array::from_fn(|n| Tank {
                now: CHEMICALS[usize::from(row[n])],
                goal: CHEMICALS[usize::from(goal[n])],
            });
        }
    }
}

/// The tanks after a tool, or None if some of them are empty.
pub(super) fn after(
    tanks: &[Tank; TANKS],
    (tool, at): (u16, usize),
    fresh: u64,
) -> Option<[Tank; TANKS]> {
    let number = |t: &Tank| CHEMICALS.iter().position(|c| *c == t.now);
    let mut row: Row = [0; TANKS];
    for (n, tank) in tanks.iter().enumerate() {
        row[n] = number(tank)? as u8;
    }
    apply(tool, &mut row, at, (fresh % CHEMICALS.len() as u64) as u8);
    Some(std::array::from_fn(|n| Tank {
        now: CHEMICALS[usize::from(row[n])],
        ..tanks[n]
    }))
}
/// How many tanks do not have yet what they want.
pub(super) fn left(tanks: &[Tank; TANKS]) -> usize {
    tanks.iter().filter(|t| t.now != t.goal).count()
}
/// Whether every tank has something in it. One that was built anew has not.
pub(super) fn runs(tanks: &[Tank; TANKS]) -> bool {
    tanks.iter().all(|t| t.now != 0 && t.goal != 0)
}

fn named(raw: u16) -> String {
    let name = blocks::name(raw.into());
    name.unwrap_or("something".into()).into()
}

fn page(tanks: Option<&[Tank; TANKS]>) -> ComfortResult<Dialog> {
    let mut new = card("card.synth", &named(PROCESSOR), PROCESSOR.into())?;
    let Some(tanks) = tanks else {
        return new
            .text("Place 10 Chemsynth Tanks in a row to the right of the processor.")
            .close_button("Close")
            .build();
    };
    if runs(tanks) {
        new = new.text(format!(
            "{} tanks to go. The small square in a tank shows what it wants.",
            left(tanks)
        ));
        for (n, tank) in tanks.iter().enumerate() {
            let line = match tank.now == tank.goal {
                true => format!("{}. {}, done", n + 1, named(tank.now)),
                false => format!("{}. {}, wants {}", n + 1, named(tank.now), named(tank.goal)),
            };
            new = new.entry(item(tank.now.into())?, line);
        }
        new = new
            .spacer()
            .header("Tools")
            .text("Use one on a tank. Each use takes a chemical like the one in that tank.");
    } else {
        new = new.text(format!(
            "Give every tank the chemical it wants, and you get a {}. You need {NEEDED} of each chemical to begin, and a few of them for the tools.",
            named(SYNTHETIC)
        ));
        for raw in CHEMICALS {
            new = new.entry(item(raw.into())?, named(raw));
        }
        new = new.spacer().header("Tools");
    }
    for (raw, _, text) in TOOLS {
        new = new.entry(item(raw.into())?, format!("{}: {text}", named(raw)));
    }
    new.push_button(match runs(tanks) {
        true => act("stop", "Stop", Tone::Danger),
        false => act("start", "Start", Tone::Primary),
    })
    .close_button("Close")
    .build()
}

impl Connections {
    /// The page of a processor, for the wrench on it or on one of its tanks.
    pub(super) async fn show_synth(&mut self, slot: usize, place: Sign) {
        let found = self.ledger.synth(&place.world, place.place).await;
        let (at, tanks) = found.unwrap_or((place.place, None));
        let place = Sign {
            place: at,
            raw: PROCESSOR.into(),
            ..place
        };
        self.show_card(slot, page(tanks.as_ref()), View::Synth(place));
    }

    pub(super) async fn synthesize(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        act: Act,
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let farm = &mut self.farm;
        let done = self
            .ledger
            .synth_later(account, &place.world, (place.place, place.raw), act, |n| {
                farm.below(n)
            })
            .await?;
        self.sync(state, account).await?;
        let text = match act {
            Act::Start => "The Chemsynth Processor bubbles to life!".into(),
            Act::Stop => "You stopped the synthesis.".into(),
            Act::Use(_) if done.solved => {
                format!("Synthesis complete! You made a {}.", named(SYNTHETIC))
            }
            Act::Use(_) => format!("{} tanks to go.", done.left),
        };
        let changes = done.tiles.into_iter().map(|((x, y), cell, tank)| {
            let there = signs::attachment(TANK.into(), &Words::Tank(tank));
            tools::Change::Tile {
                world: place.world.clone(),
                place: (x, y),
                frame: tools::tile_frame(x, y, cell, Some(&there)),
                experience: 0,
                seen: Vec::new(),
            }
        });
        let mut changes: Vec<_> = changes.collect();
        if let (true, Some(tools::Change::Tile { experience, .. })) =
            (done.solved, changes.first_mut())
        {
            *experience = SOLVED;
        }
        changes.push(tools::Change::Answer(text));
        let ticket = done.ticket;
        let changes = changes.into_iter().map(|change| tools::Unconfirmed {
            ticket,
            account,
            change,
        });
        self.unconfirmed.extend(changes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(tool: u16, at: usize) -> Row {
        let mut row = [0, 1, 1, 2, 3, 4, 0, 1, 2, 3];
        apply(tool, &mut row, at, 4);
        row
    }

    #[test]
    fn tools_do_what_their_pages_say() {
        assert_eq!(used(SOLVENT, 2), [0, 1, 2, 3, 4, 0, 1, 2, 3, 4]);
        assert_eq!(used(SOLVENT, 9), [0, 1, 1, 2, 3, 4, 0, 1, 2, 4]);
        for at in [1, 2] {
            assert_eq!(used(CATALYST, at), [0, 2, 2, 2, 3, 4, 0, 1, 2, 3]);
        }
        assert_eq!(used(CATALYST, 5)[5], 0);
        assert_eq!(used(STIRRER, 4), [0, 1, 1, 4, 3, 2, 0, 1, 2, 3]);
        assert_eq!(used(REPLICATOR, 0), [0, 0, 1, 1, 2, 3, 4, 0, 1, 2]);
        assert_eq!(used(CENTRIFUGE, 2), [3, 2, 1, 1, 0, 4, 0, 1, 2, 3]);
        // There is nothing beside the ends.
        let same = used(0, 0);
        for (tool, at) in [
            (STIRRER, 0),
            (STIRRER, 9),
            (REPLICATOR, 9),
            (CENTRIFUGE, 0),
            (CENTRIFUGE, 9),
        ] {
            assert_eq!(used(tool, at), same);
        }
        let mut all = [4; TANKS];
        apply(CATALYST, &mut all, 9, 0);
        assert_eq!(all, [0; TANKS]);
    }

    #[test]
    fn puzzles_are_no_gift_and_clients_get_both_chemicals() {
        let mut n = 7u64;
        let mut below = |most: u64| {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (n >> 33) % most
        };
        for _ in 0..200 {
            let tanks = puzzle(&mut below);
            assert!(runs(&tanks) && left(&tanks) >= LEAST);
            assert!(tanks.iter().all(|t| CHEMICALS.contains(&t.goal)));
            assert!(page(Some(&tanks)).is_ok());
        }
        assert!(page(None).is_ok() && page(Some(&[Tank::default(); TANKS])).is_ok());
        let words = Words::Tank(Tank {
            now: 916,
            goal: 924,
        });
        assert_eq!(Words::read(&words.detail()), Some(words.clone()));
        let (flag, bytes) = signs::attachment(TANK.into(), &words);
        assert_eq!(
            (flag, &bytes[..]),
            (0x1_0000, &[53, 148, 3, 0, 0, 156, 3, 0, 0][..])
        );
        // A new tank needs its bytes too.
        assert_eq!(Tank::default().bytes().len(), 9);
        assert!(after(&[Tank::default(); TANKS], (SOLVENT, 0), 0).is_none());
    }
}
