//! The forge and its anvil. Fuel heats a forge, which cools by itself, and what lies hidden in
//! some blocks becomes blades and jewelry on the anvil to its left.
use super::cards::{card, item, View};
use super::signs::{self, Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog};
use serde::{Deserialize, Serialize};

pub(super) const FORGE: u16 = 3194;
pub(super) const ANVIL: u16 = 3176;
pub(super) const FORGE_PRICE: u16 = 200;
pub(super) const ANVIL_PRICE: u16 = 150;
/// To be worn at the anvil.
pub(super) const APRON: u16 = 3178;
pub(super) const APRON_PRICE: u16 = 100;
pub(super) const FUEL: u16 = 3196;
/// One set is used up for each work.
pub(super) const TOOLS: u16 = 3180;
/// What the store sells for it, and for how many gems a pack.
pub(super) const SUPPLIES: [(u16, u16); 2] = [(TOOLS, 25), (FUEL, 15)];

/// Degrees that one fuel gives and one work takes, the most, and what the anvil needs.
const STEP: u32 = 100;
const MOST: u32 = 1500;
const NEEDED: u32 = 1000;
/// Milliseconds in which a forge loses one degree.
const COOLS: u64 = 6_000;
/// Of the material for one work.
pub(super) const PIECES: u32 = 10;
/// Experience for one work.
const FORGED: u64 = 40;

/// What it makes, the material, the block that hides it, and one of how many does.
type Work = (u16, u16, u16, u64);
/// Sorted by result.
#[rustfmt::skip]
const WORKS: [Work; 8] = [
    (3190, 3186, 186, 5),   // Sword Blade, steel fragments in steel
    (3192, 3184, 336, 10),  // Warrior's Shield, fragments in stone walls
    (3614, 3612, 10, 20),   // Pick Blade, deep iron in rock
    (3744, 3762, 442, 20),  // Shark-Tooth Necklace, teeth in sand
    (4180, 4178, 162, 5),   // Spiked Collar, spikes in death spikes
    (6332, 6330, 380, 20),  // Flaming Feathers, embers in lava rock
    (6844, 6838, 378, 10),  // Amber Necklace, resin in amber glass
    (11236, 9402, 262, 5),  // Magic Infused Blade, magic ingots in crystal
];

fn works() -> impl Iterator<Item = &'static Work> {
    let known = |raw: u16| blocks::exists(raw.into());
    WORKS.iter().filter(move |w| known(w.0) && known(w.1))
}
pub(super) fn made() -> impl Iterator<Item = u16> {
    WORKS.iter().map(|w| w.0).chain([APRON])
}
/// What players only hold.
pub(super) fn goods() -> impl Iterator<Item = u16> {
    WORKS.iter().map(|w| w.1).chain([FUEL, TOOLS])
}
pub(super) fn is_material(raw: u32) -> bool {
    WORKS.iter().any(|w| u32::from(w.1) == raw)
}
pub(super) fn material_of(made: u16) -> Option<u16> {
    works().find(|w| w.0 == made).map(|w| w.1)
}
/// What a block hides that is lost for good. `below` gives random numbers.
pub(super) fn hidden(block: u32, below: impl FnOnce(u64) -> u64) -> Option<u32> {
    let work = works().find(|w| u32::from(w.2) == block)?;
    (below(work.3) == 0).then_some(work.1.into())
}

/// How hot a forge was at some time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Forge {
    degrees: u32,
    at: u64,
}
impl Forge {
    pub fn heat(self, now: u64) -> u32 {
        let lost = now.saturating_sub(self.at) / COOLS;
        u64::from(self.degrees).saturating_sub(lost) as u32
    }
    /// With one more fuel.
    pub fn fueled(self, now: u64) -> ComfortResult<Self> {
        match self.heat(now) + STEP {
            n if n > MOST => Err(ComfortError::conflict("The Forge can't get any hotter!")),
            degrees => Ok(Self { degrees, at: now }),
        }
    }
    /// After one work.
    pub fn used(self, now: u64) -> ComfortResult<Self> {
        match self.heat(now) {
            heat if heat < NEEDED => Err(ComfortError::conflict(format!(
                "The Forge isn't hot enough ({heat}/{NEEDED} degrees). Add Nuclear Fuel!"
            ))),
            heat => Ok(Self {
                degrees: heat - STEP,
                at: now,
            }),
        }
    }
    /// Clients show the number behind it as degrees.
    pub fn bytes(self, now: u64) -> Vec<u8> {
        let mut out = vec![27];
        out.extend(self.heat(now).to_le_bytes());
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Fuel into a forge.
    Fuel,
    /// This on an anvil.
    Make(u16),
}

fn named(raw: u16) -> String {
    let name = blocks::name(raw.into());
    name.unwrap_or("something".into()).into()
}

fn page(raw: u32, heat: Option<u32>, bag: &store::Bag) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Forge".into());
    let mut new = card("card.forge", &name, raw)?.text(match heat {
        None => "Place a Forge right beside the anvil, on its right.".into(),
        Some(heat) if heat < NEEDED => {
            format!("{heat} degrees. It takes {NEEDED} to work, and each fuel adds {STEP}.")
        }
        Some(heat) => format!("{heat} degrees. Hot enough to work!"),
    });
    if raw == u32::from(FORGE) {
        return new
            .text("Use Nuclear Fuel on it. It loses one degree in six seconds.")
            .text("Work is done on an Anvil to its left.")
            .close_button("Close")
            .build();
    }
    let held = |raw: u16| bag.iter().find(|b| b.0 == raw).map_or(0, |b| b.1);
    new = new
        .text(format!(
            "Wear a {}. Each work takes {STEP} degrees and one {}. You have {}.",
            named(APRON),
            named(TOOLS),
            held(TOOLS)
        ))
        .spacer()
        .header("Works");
    for (made, material, block, _) in works() {
        let button = Button::new(&format!("forge.{made}"), named(*made), ButtonKind::Action);
        new = new
            .push_button(button.icon(item((*made).into())?))
            .text(format!(
                "{PIECES} {}, you have {}. Some {} hides it.",
                named(*material),
                held(*material),
                named(*block)
            ));
    }
    new.close_button("Close").build()
}

impl Connections {
    /// The page of a forge or an anvil.
    pub(super) async fn show_forge(
        &mut self,
        slot: usize,
        account: AccountId,
        place: Sign,
    ) -> ComfortResult<()> {
        let (bag, _, _) = self.ledger.bag(account).await?;
        let (x, y) = place.place;
        let x = x + u32::from(place.raw == u32::from(ANVIL));
        let heat = match self.ledger.words(&place.world, (x, y)).await {
            Some(Words::Forge(forge)) => Some(forge.heat(ledger::now_ms())),
            _ => None,
        };
        self.show_card(slot, page(place.raw, heat, &bag), View::Anvil(place));
        Ok(())
    }

    pub(super) async fn forge(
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
        if matches!(act, Act::Make(_)) && !self.worn[slot].contains(&APRON) {
            let text = format!("You need to wear a {} to forge!", named(APRON));
            return Err(ComfortError::conflict(text));
        }
        let now = ledger::now_ms();
        let done = self
            .ledger
            .forge_later(account, &place.world, (place.place, place.raw), act, now)
            .await?;
        self.sync(state, account).await?;
        let (x, y) = done.place;
        let heat = done.forge.heat(now);
        let (text, experience) = match act {
            Act::Fuel if heat >= NEEDED => {
                let text = format!("The Forge is at {heat} degrees. Ready to forge!");
                (text, 0)
            }
            Act::Fuel => (format!("The Forge is at {heat} degrees."), 0),
            Act::Make(raw) => (format!("You forged a {}!", named(raw)), FORGED),
        };
        let there = signs::attachment(FORGE.into(), &Words::Forge(done.forge));
        let tile = tools::Change::Tile {
            world: place.world,
            place: done.place,
            frame: tools::tile_frame(x, y, done.cell, Some(&there)),
            experience,
            seen: Vec::new(),
        };
        let changes = [tile, tools::Change::Answer(text)];
        self.unconfirmed
            .extend(changes.map(|change| tools::Unconfirmed {
                ticket: done.ticket,
                account,
                change,
            }));
        Ok(())
    }
}

/// The result that a button of the page stands for.
pub(super) fn chosen(action: &str) -> Option<u16> {
    let raw = action.strip_prefix("forge.")?.parse().ok()?;
    material_of(raw).map(|_| raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forge_heats_cools_and_is_used() {
        let mut forge = Forge::default();
        assert!(forge.used(0).is_err());
        for _ in 0..15 {
            forge = forge.fueled(1_000).unwrap();
        }
        assert_eq!(forge.heat(1_000), 1500);
        assert!(forge.fueled(1_000).is_err());
        // A hundred degrees in ten minutes.
        assert_eq!(forge.heat(601_000), 1400);
        assert_eq!(forge.used(601_000).unwrap().heat(601_000), 1300);
        assert!(forge.used(1_000 + 501 * COOLS).is_err());
        assert_eq!(forge.heat(u64::MAX), 0);
        let words = Words::Forge(forge);
        assert_eq!(Words::read(&words.detail()), Some(words));
        assert_eq!(forge.bytes(1_000), [27, 220, 5, 0, 0]);
    }

    #[test]
    fn every_material_is_for_one_work_and_hides_in_one_block() {
        assert!(WORKS.windows(2).all(|w| w[0].0 < w[1].0));
        for w in &WORKS {
            assert_eq!(WORKS.iter().filter(|o| o.1 == w.1 || o.2 == w.2).count(), 1);
            assert!(is_material(w.1.into()) && w.3 > 1);
        }
        // This test knows no item file, so nothing is hidden.
        assert!(hidden(10, |_| 0).is_none());
    }
}
