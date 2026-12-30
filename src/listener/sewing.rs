//! Sewing machines. Three pieces of cloth with the right stitches make clothes and decoration.
//! What is in a machine belongs to its tile, and a punch gives it back.
use super::cards::{act, card, item, View};
use super::signs::{self, Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Tone, Values};
use crate::permissions::WorldAction;
use serde::{Deserialize, Serialize};

pub(super) const MACHINE: u16 = 3354;
pub(super) const PRICE: u16 = 200;

const RED: u16 = 3336;
const GREEN: u16 = 3338;
const BLUE: u16 = 3340;
const BLACK: u16 = 3342;
const WHITE: u16 = 3344;
const GREY: u16 = 3346;
const YELLOW: u16 = 3348;
const PURPLE: u16 = 3350;
const AQUA: u16 = 3352;
const FLORAL: u16 = 4804;
const WOOL: u16 = 3892;
const WOOD: u16 = 8938;
/// What sheep give, and how much of it makes a bolt.
const FLEECE: u16 = 3890;
const FLEECES: u32 = 4;
/// What becomes of pieces that belong to no pattern.
const MESS: u16 = 3358;
/// Experience for something that was sewn.
const SEWN: u64 = 15;

/// What the store sells for sewing, and for how many gems a pack. Wool bolts are made.
#[rustfmt::skip]
pub(super) const BOLTS: [(u16, u16); 11] = [
    (RED, 20), (GREEN, 20), (BLUE, 20), (BLACK, 20), (WHITE, 20), (GREY, 20), (YELLOW, 20),
    (PURPLE, 20), (AQUA, 20), (FLORAL, 25), (WOOD, 25),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stitch {
    /// Only for the first piece, which needs no other.
    Normal,
    Straight,
    Zigzag,
    Overcasting,
    Saddle,
    Blind,
    Locking,
    Triple,
}
use Stitch::*;
/// Those to choose from, and the level that a player needs.
const STITCHES: [(Stitch, &str, u32); 7] = [
    (Straight, "Straight", 1),
    (Zigzag, "Zigzag", 2),
    (Overcasting, "Overcasting", 4),
    (Saddle, "Saddle", 6),
    (Blind, "Blind", 8),
    (Locking, "Locking", 10),
    (Triple, "Triple Stretch", 12),
];
impl Stitch {
    fn name(self) -> &'static str {
        let found = STITCHES.iter().find(|s| s.0 == self);
        found.map_or("Normal", |s| s.1)
    }
    fn level(self) -> u32 {
        STITCHES.iter().find(|s| s.0 == self).map_or(1, |s| s.2)
    }
}

/// What it makes and how much of it, the first bolt, and the others with their stitches.
type Pattern = (u16, u8, u16, (Stitch, u16), (Stitch, u16));
/// In the order of the item file.
#[rustfmt::skip]
const PATTERNS: [Pattern; 105] = [
    (3356, 1, YELLOW, (Triple, YELLOW), (Blind, GREY)),
    (3360, 1, RED, (Straight, WHITE), (Straight, RED)),
    (3362, 1, GREEN, (Straight, WHITE), (Straight, GREEN)),
    (3364, 1, BLUE, (Straight, WHITE), (Straight, BLUE)),
    (3366, 1, PURPLE, (Straight, WHITE), (Straight, PURPLE)),
    (3368, 1, GREY, (Straight, WHITE), (Straight, GREY)),
    (3370, 1, BLACK, (Straight, WHITE), (Straight, BLACK)),
    (3372, 1, GREY, (Zigzag, RED), (Overcasting, RED)),
    (3374, 1, GREY, (Zigzag, YELLOW), (Overcasting, YELLOW)),
    (3376, 1, GREY, (Zigzag, BLACK), (Overcasting, BLACK)),
    (3378, 1, GREY, (Zigzag, BLUE), (Overcasting, BLUE)),
    (3380, 1, GREY, (Zigzag, GREY), (Overcasting, GREY)),
    (3382, 1, RED, (Saddle, RED), (Locking, BLACK)),
    (3384, 1, BLUE, (Straight, BLUE), (Zigzag, WHITE)),
    (3386, 1, AQUA, (Triple, AQUA), (Blind, WHITE)),
    (3388, 1, BLACK, (Overcasting, BLACK), (Straight, GREY)),
    (3390, 1, WHITE, (Locking, WHITE), (Blind, BLACK)),
    (3392, 1, PURPLE, (Saddle, PURPLE), (Triple, GREY)),
    (3514, 1, RED, (Triple, PURPLE), (Blind, BLACK)),
    (3516, 1, WHITE, (Zigzag, GREY), (Straight, YELLOW)),
    (worms::LEASH, 1, RED, (Locking, GREY), (Saddle, BLACK)),
    (3776, 1, PURPLE, (Saddle, PURPLE), (Blind, GREY)),
    (3778, 1, YELLOW, (Triple, WHITE), (Saddle, YELLOW)),
    (3780, 1, GREEN, (Blind, GREEN), (Locking, WHITE)),
    (3912, 1, WOOL, (Locking, GREY), (Triple, WOOL)),
    (4130, 1, GREY, (Saddle, RED), (Blind, YELLOW)),
    (4274, 1, WOOL, (Saddle, RED), (Triple, GREEN)),
    (4276, 1, WOOL, (Blind, WOOL), (Locking, AQUA)),
    (4382, 5, RED, (Triple, WHITE), (Blind, GREY)),
    (4384, 5, BLUE, (Overcasting, AQUA), (Locking, BLUE)),
    (4386, 5, WHITE, (Locking, WHITE), (Triple, GREY)),
    (4388, 5, GREEN, (Straight, GREEN), (Saddle, GREY)),
    (4390, 5, YELLOW, (Zigzag, WHITE), (Overcasting, YELLOW)),
    (4392, 5, RED, (Zigzag, WHITE), (Zigzag, RED)),
    (4394, 5, YELLOW, (Blind, GREEN), (Blind, GREEN)),
    (4396, 5, BLUE, (Triple, BLACK), (Triple, AQUA)),
    (4398, 5, BLACK, (Overcasting, GREY), (Overcasting, BLACK)),
    (4402, 1, WHITE, (Locking, RED), (Straight, WOOL)),
    (4404, 1, BLUE, (Overcasting, WOOL), (Saddle, BLUE)),
    (4406, 1, WOOL, (Zigzag, GREY), (Triple, GREY)),
    (4408, 1, YELLOW, (Blind, WOOL), (Saddle, RED)),
    (4476, 1, AQUA, (Locking, PURPLE), (Saddle, GREEN)),
    (4806, 1, FLORAL, (Saddle, RED), (Zigzag, YELLOW)),
    (4808, 1, GREEN, (Triple, FLORAL), (Overcasting, PURPLE)),
    (4950, 1, WHITE, (Locking, WHITE), (Zigzag, GREY)),
    (4952, 1, BLACK, (Locking, BLACK), (Zigzag, GREY)),
    (5428, 1, RED, (Overcasting, BLACK), (Straight, RED)),
    (5430, 1, GREEN, (Blind, BLACK), (Straight, GREEN)),
    (5432, 1, BLUE, (Blind, BLACK), (Straight, BLUE)),
    (5434, 1, BLACK, (Overcasting, BLACK), (Straight, BLACK)),
    (6770, 1, BLUE, (Saddle, BLUE), (Blind, PURPLE)),
    (6774, 1, RED, (Straight, RED), (Overcasting, RED)),
    (6776, 1, BLUE, (Triple, BLUE), (Blind, BLUE)),
    (6778, 1, PURPLE, (Locking, PURPLE), (Zigzag, PURPLE)),
    (7428, 1, GREEN, (Zigzag, GREEN), (Triple, GREEN)),
    (8596, 1, FLORAL, (Locking, BLACK), (Saddle, YELLOW)),
    (8598, 1, FLORAL, (Overcasting, WHITE), (Blind, RED)),
    (8844, 1, WHITE, (Zigzag, WHITE), (Locking, WOOL)),
    (8846, 1, WHITE, (Zigzag, BLACK), (Locking, WOOL)),
    (8848, 1, WHITE, (Triple, BLACK), (Saddle, WOOL)),
    (8908, 1, WOOD, (Overcasting, BLUE), (Saddle, WOOD)),
    (9294, 1, RED, (Overcasting, YELLOW), (Blind, RED)),
    (10036, 1, GREEN, (Overcasting, YELLOW), (Zigzag, GREEN)),
    (10038, 1, RED, (Saddle, WHITE), (Blind, RED)),
    (10040, 1, BLUE, (Blind, GREEN), (Saddle, BLUE)),
    (10042, 1, YELLOW, (Zigzag, WHITE), (Saddle, YELLOW)),
    (10276, 1, WOOL, (Zigzag, GREY), (Saddle, GREEN)),
    (10520, 1, RED, (Locking, GREEN), (Straight, GREEN)),
    (10564, 1, WOOL, (Straight, WOOL), (Straight, WHITE)),
    (10588, 1, RED, (Zigzag, WOOL), (Triple, FLORAL)),
    (10706, 1, GREEN, (Saddle, WOOL), (Zigzag, GREEN)),
    (10770, 1, PURPLE, (Locking, WHITE), (Straight, FLORAL)),
    (10772, 1, WHITE, (Blind, PURPLE), (Saddle, WOOL)),
    (11212, 1, FLORAL, (Overcasting, YELLOW), (Saddle, RED)),
    (11214, 1, FLORAL, (Triple, RED), (Locking, YELLOW)),
    (11262, 1, WOOL, (Blind, YELLOW), (Zigzag, BLACK)),
    (11264, 1, WOOL, (Saddle, BLACK), (Overcasting, YELLOW)),
    (11644, 1, YELLOW, (Zigzag, BLUE), (Saddle, RED)),
    (11648, 1, YELLOW, (Zigzag, BLUE), (Overcasting, RED)),
    (11806, 1, RED, (Straight, WHITE), (Triple, WOOL)),
    (12444, 1, BLACK, (Overcasting, GREY), (Locking, BLACK)),
    (12512, 1, RED, (Overcasting, RED), (Locking, GREY)),
    (12514, 1, WHITE, (Straight, YELLOW), (Straight, WHITE)),
    (12516, 1, BLACK, (Overcasting, GREY), (Zigzag, BLACK)),
    (12518, 1, WHITE, (Overcasting, RED), (Straight, WHITE)),
    (12536, 1, RED, (Saddle, RED), (Saddle, RED)),
    (12538, 1, GREEN, (Locking, GREEN), (Locking, GREEN)),
    (13074, 1, BLACK, (Overcasting, RED), (Straight, YELLOW)),
    (13354, 1, GREEN, (Overcasting, BLUE), (Straight, YELLOW)),
    (13356, 1, RED, (Overcasting, YELLOW), (Straight, WHITE)),
    (13376, 1, WHITE, (Overcasting, PURPLE), (Straight, PURPLE)),
    (13448, 1, BLUE, (Overcasting, WHITE), (Straight, WHITE)),
    (13450, 1, BLACK, (Overcasting, RED), (Straight, AQUA)),
    (14118, 1, BLACK, (Zigzag, YELLOW), (Blind, AQUA)),
    (14124, 1, WHITE, (Blind, BLACK), (Straight, BLUE)),
    (14354, 1, AQUA, (Zigzag, WHITE), (Blind, PURPLE)),
    (15142, 1, PURPLE, (Zigzag, WHITE), (Blind, RED)),
    (15168, 15, RED, (Zigzag, BLACK), (Blind, YELLOW)),
    (15206, 1, PURPLE, (Zigzag, WHITE), (Blind, WHITE)),
    (15250, 1, AQUA, (Zigzag, GREEN), (Straight, YELLOW)),
    (15410, 1, WOOL, (Zigzag, WOOL), (Straight, WOOL)),
    (15960, 1, BLACK, (Straight, BLACK), (Triple, RED)),
    (16004, 1, GREEN, (Straight, YELLOW), (Zigzag, YELLOW)),
    (16098, 1, AQUA, (Straight, BLUE), (Zigzag, WHITE)),
    (16344, 1, AQUA, (Straight, BLUE), (Zigzag, RED)),
];

fn patterns() -> impl Iterator<Item = &'static Pattern> {
    let known = |raw: u16| blocks::exists(raw.into());
    PATTERNS
        .iter()
        .filter(move |p| known(p.0) && known(p.2) && known(p.3 .1) && known(p.4 .1))
}
/// What players only hold.
pub(super) fn goods() -> impl Iterator<Item = u16> {
    let cloth = BOLTS.iter().map(|b| b.0);
    cloth.chain([WOOL, FLEECE]).chain(worms::threads())
}
/// The bolt that wool or the thread of silkworms becomes.
pub(super) fn spun(raw: u16) -> Option<u16> {
    let thread = worms::threads().position(|t| t == raw);
    match raw {
        FLEECE => Some(WOOL),
        // Bolts have the colors in the same order.
        _ => thread.map(|n| RED + 2 * n as u16),
    }
}
/// Everything that comes out of a machine. The store does not sell it.
pub(super) fn made() -> impl Iterator<Item = u16> {
    PATTERNS.iter().map(|p| p.0).chain([MESS])
}
pub(super) fn sewable(raw: u32) -> bool {
    goods().any(|g| u32::from(g) == raw)
}

/// What is in a machine, at most two pieces.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Sewing(pub Vec<(Stitch, u16)>);

/// What somebody does with a machine. It is applied to what is there by then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Another piece, with a stitch unless it is the first.
    Add(u16, Option<Stitch>),
    /// Wool or thread becomes a bolt.
    Spin(u16),
    /// Takes the pieces out again.
    Undo,
}

/// What an act costs and gives, and what is in the machine after it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Step {
    pub next: Sewing,
    pub takes: (u16, u32),
    pub gives: Vec<(u16, u32)>,
}

impl Sewing {
    pub fn after(&self, act: Act, level: u32) -> ComfortResult<Step> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        let mut next = self.clone();
        match act {
            Act::Spin(raw) => match spun(raw) {
                Some(bolt) => Ok(Step {
                    next,
                    takes: (raw, FLEECES),
                    gives: vec![(bolt, 1)],
                }),
                None => refuse("Nobody can spin that."),
            },
            Act::Undo if self.0.is_empty() => refuse("Nothing is in this machine."),
            Act::Undo => Ok(Step {
                next: Self::default(),
                takes: (0, 0),
                gives: self.0.iter().map(|p| (p.1, 1)).collect(),
            }),
            Act::Add(raw, stitch) => {
                if spun(raw).is_some() || !sewable(raw.into()) {
                    return refuse("Nobody can sew that.");
                }
                let stitch = match (self.0.is_empty(), stitch) {
                    (true, _) => Normal,
                    (false, None | Some(Normal)) => return refuse("Choose a stitch first."),
                    (false, Some(stitch)) if stitch.level() > level => {
                        return refuse("You haven't unlocked that stitch yet!")
                    }
                    (false, Some(stitch)) => stitch,
                };
                next.0.push((stitch, raw));
                let gives = match next.0[..] {
                    [(_, first), second, third] => {
                        next = Self::default();
                        let fits = |p: &&Pattern| (p.2, p.3, p.4) == (first, second, third);
                        let (raw, count) = patterns().find(fits).map_or((MESS, 1), |p| (p.0, p.1));
                        vec![(raw, count.into())]
                    }
                    _ => Vec::new(),
                };
                Ok(Step {
                    next,
                    takes: (raw, 1),
                    gives,
                })
            }
        }
    }
    /// The bytes that clients read behind the tile: a list of the bolts.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![32];
        out.extend((self.0.len() as u32).to_le_bytes());
        out.extend(self.0.iter().flat_map(|p| u32::from(p.1).to_le_bytes()));
        out
    }
}

fn named(raw: u16) -> String {
    blocks::name(raw.into())
        .unwrap_or("something".into())
        .into()
}
fn piece((stitch, raw): (Stitch, u16)) -> String {
    format!("{} stitch: {}", stitch.name(), named(raw))
}

/// Patterns on one page of the book.
const ROWS: usize = 8;

fn book(sewing: &Sewing, level: u32, page: usize) -> ComfortResult<Dialog> {
    let mut new = card("card.sewing", &named(MACHINE), MACHINE.into())?;
    if sewing.0.is_empty() {
        new = new
            .text("Use a bolt of cloth on it, then two more and choose a stitch for each.")
            .text(format!(
                "{FLEECES} wool or {FLEECES} silk threads of a color become a bolt."
            ));
    }
    for one in &sewing.0 {
        new = new.entry(item(one.1.into())?, piece(*one));
    }
    // Those that go on from what is in there.
    let fits = |p: &&Pattern| {
        let all = [(Normal, p.2), p.3, p.4];
        sewing.0.iter().zip(all).all(|(is, wanted)| *is == wanted)
    };
    let all: Vec<_> = patterns().filter(fits).collect();
    let pages = all.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    new = new.spacer().header("Pattern book").text(match all.len() {
        0 => "No pattern goes on from here. Punch the machine to take it out.".to_owned(),
        n => format!("{n} patterns. Page {} of {pages}.", page + 1),
    });
    for p in all.iter().skip(page * ROWS).take(ROWS) {
        let least = p.3 .0.level().max(p.4 .0.level());
        let label = match least > level {
            true => format!("{} (level {least})", named(p.0)),
            false => named(p.0),
        };
        let button = Button::new(&format!("pattern.{}", p.0), label, ButtonKind::Action);
        new = new.push_button(button.icon(item(p.0.into())?));
    }
    new.when(page + 1 < pages, |d| {
        d.push_button(act("next", "Next page", Tone::Plain))
    })
    .when(page > 0, |d| {
        d.push_button(act("previous", "Previous page", Tone::Plain))
    })
    .close_button("Close")
    .build()
}

fn pattern_page((raw, count, first, second, third): &Pattern) -> ComfortResult<Dialog> {
    let mut new = card("card.pattern", &named(*raw), (*raw).into())?;
    if *count > 1 {
        new = new.text(format!("Makes {count} at once."));
    }
    for one in [(Normal, *first), *second, *third] {
        let level = one.0.level();
        let line = match level {
            1 => piece(one),
            _ => format!("{}, from level {level}", piece(one)),
        };
        new = new.entry(item(one.1.into())?, line);
    }
    new.push_button(act("back", "Back", Tone::Plain))
        .close_button("Close")
        .build()
}

fn question(raw: u16, sewing: &Sewing, level: u32) -> ComfortResult<Dialog> {
    let mut new = card("card.stitch", &format!("Sew {}", named(raw)), raw.into())?;
    for one in &sewing.0 {
        new = new.entry(item(one.1.into())?, piece(*one));
    }
    new = new.spacer().text("Which stitch for this one?");
    for (stitch, name, least) in STITCHES {
        new = match least > level {
            true => new.text(format!("{name}, from level {least}")),
            false => new.push_button(act(
                &format!("stitch.{}", stitch as u8),
                &format!("{name} Stitch"),
                Tone::Primary,
            )),
        };
    }
    new.close_button("Cancel").build()
}
/// The stitch of a button of [`question`].
pub(super) fn chosen(action: &str) -> Option<Stitch> {
    let number: u8 = action.strip_prefix("stitch.")?.parse().ok()?;
    let mut all = STITCHES.iter().map(|s| s.0);
    all.find(|s| *s as u8 == number)
}

impl Connections {
    pub(super) fn show_sewing(&mut self, slot: usize, place: Sign, sewing: &Sewing, page: usize) {
        let dialog = book(sewing, self.level_of(slot), page);
        self.show_card(slot, dialog, View::Sewing(place, page));
    }

    pub(super) async fn answer_sewing(
        &mut self,
        slot: usize,
        (place, page): (Sign, usize),
        (action, _): (&str, &Values),
    ) -> ComfortResult<()> {
        let number = action.strip_prefix("pattern.").and_then(|n| n.parse().ok());
        if let Some(pattern) = number.and_then(|n: u16| PATTERNS.iter().find(|p| p.0 == n)) {
            self.show_card(slot, pattern_page(pattern), View::Sewing(place, page));
            return Ok(());
        }
        let page = match action {
            "next" => page + 1,
            "previous" => page.saturating_sub(1),
            "back" => page,
            _ => return Ok(()),
        };
        let words = self.ledger.words(&place.world, place.place).await;
        if let Some(Words::Sewing(sewing)) = words {
            self.show_sewing(slot, place, &sewing, page);
        }
        Ok(())
    }

    /// A bolt or wool goes into a machine, or a punch takes the pieces out.
    pub(super) async fn sew(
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
        let level = self.level_of(slot);
        if let Act::Add(raw, None) = act {
            let words = self.ledger.words(&place.world, place.place).await;
            let begun = match words {
                Some(Words::Sewing(sewing)) if !sewing.0.is_empty() => Some(sewing),
                _ => None,
            };
            if let Some(sewing) = begun {
                // Whoever may not use it hears so before any question.
                let action = WorldAction::ModifyObjects;
                let may = self.ledger.may(account, &place.world, action, place.place);
                may.await?;
                self.show_card(
                    slot,
                    question(raw, &sewing, level),
                    View::Stitch(place, raw),
                );
                return Ok(());
            }
        }
        let at = (place.place, place.raw);
        let sewn = self
            .ledger
            .sew_later(account, &place.world, at, act, level)
            .await?;
        self.sync(state, account).await?;
        let (text, experience) = match (act, sewn.gives.first()) {
            (Act::Spin(_), Some((bolt, _))) => (format!("You spun {}.", named(*bolt)), 0),
            (Act::Undo, _) => ("You take the pieces out.".into(), 0),
            (_, None) => ("Now add the next bolt!".into(), 0),
            (_, Some((MESS, _))) => {
                let text = "This doesn't seem to make sense... You got a Patchwork Mess.";
                (text.into(), 0)
            }
            (_, Some((raw, 1))) => (format!("SEWING! You made {}.", named(*raw)), SEWN),
            (_, Some((raw, n))) => (format!("SEWING! You made {n} {}.", named(*raw)), SEWN),
        };
        let (x, y) = place.place;
        let there = signs::attachment(place.raw, &Words::Sewing(sewn.next));
        let tile = tools::Change::Tile {
            world: place.world,
            place: place.place,
            frame: tools::tile_frame(x, y, sewn.cell, Some(&there)),
            experience,
            seen: Vec::new(),
        };
        for change in [tile, tools::Change::Answer(text)] {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket: sewn.ticket,
                account,
                change,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: &[(Stitch, u16)], act: Act, level: u32) -> ComfortResult<Step> {
        Sewing(start.to_vec()).after(act, level)
    }

    #[test]
    fn no_two_patterns_need_the_same_and_the_table_is_sorted() {
        assert!(PATTERNS.windows(2).all(|w| w[0].0 < w[1].0));
        for (n, p) in PATTERNS.iter().enumerate() {
            let same = |o: &&Pattern| (o.2, o.3, o.4) == (p.2, p.3, p.4);
            assert_eq!(PATTERNS.iter().filter(same).count(), 1, "{n}");
            assert!((1..=15).contains(&p.1) && p.3 .0 != Normal && p.4 .0 != Normal);
            for raw in [p.2, p.3 .1, p.4 .1] {
                assert!(raw != FLEECE && sewable(raw.into()));
            }
        }
        assert!(STITCHES.windows(2).all(|w| w[0].2 < w[1].2));
        assert!(BOLTS.iter().all(|b| sewable(b.0.into()) && b.0 != WOOL));
    }

    #[test]
    fn three_pieces_make_something_and_nothing_is_lost_before() {
        let first = after(&[], Act::Add(RED, Some(Triple)), 1).unwrap();
        assert_eq!(first.next.0, [(Normal, RED)]);
        assert_eq!((first.takes, first.gives.len()), ((RED, 1), 0));
        let two = [(Normal, RED), (Straight, WHITE)];
        // This test knows no item file, so nothing is a pattern.
        let mess = after(&two, Act::Add(RED, Some(Straight)), 1).unwrap();
        assert_eq!((mess.next.0.len(), &mess.gives[..]), (0, &[(MESS, 1)][..]));
        let back = after(&two, Act::Undo, 1).unwrap();
        assert_eq!(
            (back.takes.1, &back.gives[..]),
            (0, &[(RED, 1), (WHITE, 1)][..])
        );
        let spun = after(&two, Act::Spin(FLEECE), 1).unwrap();
        assert_eq!((spun.next.0.len(), spun.takes), (2, (FLEECE, FLEECES)));
        for (act, level) in [
            (Act::Add(RED, None), 99),
            (Act::Add(RED, Some(Normal)), 99),
            (Act::Add(RED, Some(Triple)), 11),
            (Act::Add(FLEECE, Some(Straight)), 99),
            (Act::Add(2, Some(Straight)), 99),
        ] {
            assert!(after(&two, act, level).is_err(), "{act:?}");
        }
        assert!(after(&two, Act::Add(RED, Some(Triple)), 12).is_ok());
        assert!(after(&[], Act::Undo, 1).is_err());
    }

    #[test]
    fn a_world_keeps_the_pieces_and_clients_get_a_list() {
        let words = Words::Sewing(Sewing(vec![(Normal, RED), (Saddle, 300)]));
        assert_eq!(Words::read(&words.detail()), Some(words.clone()));
        let (flag, bytes) = signs::attachment(MACHINE.into(), &words);
        assert_eq!((flag, bytes[0], bytes.len()), (0x0001_0000, 32, 1 + 4 + 8));
        assert_eq!(bytes[9..], [44, 1, 0, 0]);
        for (stitch, ..) in STITCHES {
            assert_eq!(chosen(&format!("stitch.{}", stitch as u8)), Some(stitch));
        }
        assert!(chosen("stitch.0").is_none() && chosen("back").is_none());
    }
}
