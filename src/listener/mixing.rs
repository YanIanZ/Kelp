//! Laboratories and other machines that mix. Players open one with a punch, drop three kinds of
//! things into it and close it. What comes out lies where the ingredients were.
use super::cards::{act, card, item, View};
use super::signs::Sign;
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Tone};

/// A number of items.
type Amount = (u16, u16);
/// Three ingredients and the result.
type Mixture = ([Amount; 3], Amount);

const DOUGH: u16 = 956;
const CANE: u16 = 954;
const EGG: u16 = 874;
const CHEESE: u16 = 664;
const WHEAT: u16 = 880;
const RICE: u16 = 3472;
const FISH: u16 = 3468;
const SEAWEED: u16 = 846;
const BREAD: u16 = 950;
const STEEL: u16 = 186;
const REDWOOD: u16 = 888;
const HONEY: u16 = 3836;
/// White thread of silkworms, and the leash that is sewn for them.
const THREAD: u16 = 3326;
const LEASH: u16 = worms::LEASH;
const GOLD: u16 = 260;
const CRYSTAL: u16 = 262;
const RED: u16 = 916;
const YELLOW: u16 = 924;
const GREEN: u16 = 914;
const BLUE: u16 = 920;
const PINK: u16 = 918;
const SYNTHETIC: u16 = synth::SYNTHETIC;

/// Those that need only what players can get, sorted by result. The ones with a synthetic
/// chemical or something forged are Kelp's own, because Wureta wants things that nobody finds.
#[rustfmt::skip]
const MIXTURES: [Mixture; 31] = [
    ([(EGG, 1), (868, 1), (DOUGH, 4)], (BREAD, 1)),
    ([(EGG, 1), (CANE, 1), (WHEAT, 4)], (DOUGH, 1)),
    ([(CANE, 2), (DOUGH, 2), (196, 6)], (958, 1)),
    ([(962, 1), (CHEESE, 1), (DOUGH, 3)], (964, 1)),
    ([(676, 2), (CANE, 2), (DOUGH, 3)], (966, 1)),
    ([(CHEESE, 1), (866, 1), (BREAD, 2)], (968, 1)),
    ([(342, 1), (DOUGH, 4), (CANE, 4)], (1036, 1)),
    ([(BLUE, 12), (RED, 10), (YELLOW, 4)], (1384, 1)),
    ([(3192, 1), (3190, 1), (GOLD, 5)], (3160, 1)),
    ([(3190, 2), (GOLD, 10), (CRYSTAL, 5)], (3162, 1)),
    ([(SEAWEED, 1), (FISH, 3), (RICE, 10)], (3474, 1)),
    ([(3614, 2), (STEEL, 10), (100, 10)], (3588, 1)),
    ([(CHEESE, 1), (WHEAT, 2), (FISH, 3)], (3600, 1)),
    ([(LEASH, 1), (STEEL, 2), (REDWOOD, 5)], (3630, 1)),
    ([(SEAWEED, 1), (EGG, 3), (RICE, 10)], (3816, 1)),
    ([(THREAD, 10), (HONEY, 5), (SYNTHETIC, 1)], (3896, 1)),
    ([(822, 1), (RICE, 2), (WHEAT, 2)], (4410, 1)),
    ([(SYNTHETIC, 5), (YELLOW, 20), (GREEN, 20)], (4508, 1)),
    ([(SYNTHETIC, 5), (RED, 20), (YELLOW, 20)], (4510, 1)),
    ([(SYNTHETIC, 5), (PINK, 20), (BLUE, 20)], (4512, 1)),
    ([(SYNTHETIC, 5), (GREEN, 20), (BLUE, 20)], (4514, 1)),
    ([(SYNTHETIC, 3), (RED, 10), (BLUE, 10)], (4552, 1)),
    ([(1358, 10), (5374, 10), (CANE, 25)], (5376, 1)),
    ([(STEEL, 7), (REDWOOD, 20), (3932, 2)], (6236, 1)),
    ([(STEEL, 7), (REDWOOD, 20), (894, 2)], (6242, 1)),
    ([(STEEL, 20), (REDWOOD, 40), (2912, 2)], (6254, 1)),
    ([(6332, 2), (GOLD, 10), (SYNTHETIC, 3)], (6334, 1)),
    ([(STEEL, 7), (REDWOOD, 20), (1708, 2)], (6826, 1)),
    ([(STEEL, 7), (REDWOOD, 20), (3934, 2)], (6832, 1)),
    ([(STEEL, 7), (REDWOOD, 20), (904, 2)], (6938, 1)),
    ([(11236, 1), (CRYSTAL, 10), (324, 10)], (11118, 1)),
];

fn mixtures() -> impl Iterator<Item = &'static Mixture> {
    let known = |one: &Amount| blocks::exists(one.0.into());
    MIXTURES
        .iter()
        .filter(move |(parts, made)| known(made) && parts.iter().all(known))
}
/// How many recipes work with the items that Kelp knows.
pub(super) fn known() -> usize {
    mixtures().count()
}
/// Everything that comes out of a machine.
pub(super) fn made() -> impl Iterator<Item = u16> {
    MIXTURES.iter().map(|m| m.1 .0)
}

/// What a machine takes and gives at once.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Brew {
    pub takes: Vec<(u16, u32)>,
    pub gives: (u16, u32),
}

/// Mixes as often as the ingredients allow. `inside` has each kind once.
pub(super) fn mix(inside: &[(u16, u32)]) -> ComfortResult<Brew> {
    mix_from(mixtures(), inside)
}
fn mix_from<'a>(
    mut all: impl Iterator<Item = &'a Mixture>,
    inside: &[(u16, u32)],
) -> ComfortResult<Brew> {
    let refuse = |why: &str| Err(ComfortError::conflict(why));
    match inside.len() {
        0..3 => return refuse("I need 3 ingredients!"),
        3 => {}
        _ => return refuse("It won't mix more than 3 items at once!"),
    }
    let has = |raw: u16| inside.iter().find(|i| i.0 == raw).map(|i| i.1);
    let Some((parts, (raw, count))) = all.find(|m| m.0.iter().all(|p| has(p.0).is_some())) else {
        return refuse("Those items don't seem to combine!");
    };
    let times = parts
        .iter()
        .filter_map(|p| Some(has(p.0)? / u32::from(p.1)));
    let times = times.min().unwrap_or(0);
    let times = times.min(u32::from(ledger::CAPACITY as u16) / u32::from(*count));
    if times == 0 {
        return refuse("There is not enough of everything. The wrench shows the recipes.");
    }
    Ok(Brew {
        takes: parts.map(|p| (p.0, u32::from(p.1) * times)).to_vec(),
        gives: (*raw, u32::from(*count) * times),
    })
}

fn named(raw: u16) -> String {
    let name = blocks::name(raw.into());
    name.unwrap_or("something".into()).into()
}

/// Recipes on one page of the book.
const ROWS: usize = 8;

fn book(raw: u32, page: usize) -> ComfortResult<Dialog> {
    let all: Vec<_> = mixtures().collect();
    let pages = all.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let name = blocks::name(raw).unwrap_or("Laboratory".into());
    let mut new = card("card.mixer", &name, raw)?
        .text("Punch it to open it, drop three kinds of ingredients into it, and punch it again.")
        .spacer()
        .header("Recipes")
        .text(format!(
            "{} recipes. Page {} of {pages}.",
            all.len(),
            page + 1
        ));
    for (_, (made, _)) in all.iter().skip(page * ROWS).take(ROWS) {
        let button = Button::new(&format!("mix.{made}"), named(*made), ButtonKind::Action);
        new = new.push_button(button.icon(item((*made).into())?));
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

fn recipe((parts, (made, count)): &Mixture, bag: &store::Bag) -> ComfortResult<Dialog> {
    let mut new = card("card.mixture", &named(*made), (*made).into())?;
    if *count > 1 {
        new = new.text(format!("Makes {count} at once."));
    }
    for (raw, count) in parts {
        let held = bag.iter().find(|b| b.0 == *raw).map_or(0, |b| b.1);
        let line = format!("{count} {}, you have {held}", named(*raw));
        new = new.entry(item((*raw).into())?, line);
    }
    new.text("With more of everything it makes more at once.")
        .push_button(act("back", "Back", Tone::Plain))
        .close_button("Close")
        .build()
}

impl Connections {
    pub(super) fn show_mixer(&mut self, slot: usize, place: Sign, page: usize) {
        let dialog = book(place.raw, page);
        self.show_card(slot, dialog, View::Mixer(place, page));
    }

    pub(super) async fn answer_mixer(
        &mut self,
        slot: usize,
        account: AccountId,
        (place, page): (Sign, usize),
        action: &str,
    ) -> ComfortResult<()> {
        let number = action.strip_prefix("mix.").and_then(|n| n.parse().ok());
        if let Some(mixture) = number.and_then(|n: u16| mixtures().find(|m| m.1 .0 == n)) {
            let (bag, _, _) = self.ledger.bag(account).await?;
            self.show_card(slot, recipe(mixture, &bag), View::Mixer(place, page));
            return Ok(());
        }
        let page = match action {
            "next" => page + 1,
            "previous" => page.saturating_sub(1),
            "back" => page,
            _ => return Ok(()),
        };
        self.show_mixer(slot, place, page);
        Ok(())
    }
}

/// What a player reads when something was made.
pub(super) fn told((raw, count): (u16, u32)) -> String {
    match count {
        1 => format!("SCIENCE! It made {}.", named(raw)),
        n => format!("SCIENCE! It made {n} {}.", named(raw)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_no_two_need_the_same() {
        assert!(MIXTURES.windows(2).all(|w| w[0].1 .0 < w[1].1 .0));
        let kinds = |m: &Mixture| {
            let mut all = m.0.map(|p| p.0);
            all.sort_unstable();
            assert!(all.windows(2).all(|w| w[0] != w[1]));
            all
        };
        for m in &MIXTURES {
            assert_eq!(MIXTURES.iter().filter(|o| kinds(o) == kinds(m)).count(), 1);
            assert!(m.0.iter().chain([&m.1]).all(|p| (1..=200).contains(&p.1)));
            assert!(m.0.iter().all(|p| p.0 != m.1 .0));
        }
    }

    #[test]
    fn only_whole_batches_are_mixed() {
        let mix = |inside: &[(u16, u32)]| mix_from(MIXTURES.iter(), inside);
        let brew = mix(&[(DOUGH, 11), (EGG, 3), (868, 200)]).unwrap();
        assert_eq!(brew.gives, (BREAD, 2));
        assert_eq!(brew.takes, [(EGG, 2), (868, 2), (DOUGH, 8)]);
        for wrong in [
            &[(DOUGH, 11), (EGG, 3)][..],
            &[(DOUGH, 3), (EGG, 3), (868, 3)],
            &[(DOUGH, 11), (EGG, 3), (2, 3)],
            &[(DOUGH, 11), (EGG, 3), (868, 3), (2, 1)],
            &[],
        ] {
            assert!(mix(wrong).is_err(), "{wrong:?}");
        }
    }
}
