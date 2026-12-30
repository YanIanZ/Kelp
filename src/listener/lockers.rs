//! Storage boxes. The owner of a world keeps goods in them. What is inside is written nowhere
//! but in the container, so a box with 90 stacks is as cheap to change as an empty one.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Input, NoticeKind, Tone, Values};
use crate::text::{format, TextRules};
use serde::{Deserialize, Serialize};

/// Only the owner of the world opens it, not even co-owners.
pub(super) const VAULT: u32 = 8878;
/// Number, gems, stacks that fit, and the action in the item file.
pub(super) const BOXES: [(u16, u16, usize, u8); 5] = [
    (6286, 100, 20, 97),
    (6288, 200, 40, 97),
    (6290, 400, 90, 97),
    (8878, 200, 20, 130),
    (10584, 150, 20, 97),
];
/// Each can become the next one.
const LEVELS: [u32; 3] = [6286, 6288, 6290];
/// Items on one page.
const ROWS: usize = 10;
/// Moves that the owner can read about.
const MOVES: usize = 10;
const FIND: TextRules = TextRules::line(0, 30);

/// How many stacks fit.
pub(super) fn places(raw: u32) -> usize {
    let found = BOXES.iter().find(|b| u32::from(b.0) == raw);
    found.map_or(0, |b| b.2)
}
/// The next level, and the gems for it, which is what that costs more.
pub(super) fn upgrade(raw: u32) -> Option<(u32, u64)> {
    let next = *LEVELS.get(LEVELS.iter().position(|l| *l == raw)? + 1)?;
    let price = |raw| BOXES.iter().find(|b| u32::from(b.0) == raw).map(|b| b.1);
    Some((next, price(next)?.checked_sub(price(raw)?)?.into()))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Move {
    /// Of the player at that time.
    pub name: String,
    pub put: bool,
    pub what: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Locker {
    /// The oldest first.
    pub moves: Vec<Move>,
    /// All that ever happened. The ledger refuses a change of nothing, which ten equal moves
    /// in the same millisecond would look like.
    pub made: u64,
    /// Whether the tile names a container.
    #[serde(skip)]
    pub full: bool,
}
impl Locker {
    pub fn after(&self, name: &str, put: bool, what: String, at: u64) -> Self {
        let mut next = self.clone();
        next.made += 1;
        next.moves.push(Move {
            name: name.into(),
            put,
            what,
            at,
        });
        let more = next.moves.len().saturating_sub(MOVES);
        next.moves.drain(..more);
        next
    }
}

/// What somebody does with a box. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Put(u32, u32),
    /// More of everything that is in there, but one of each of these stays in the bag.
    Stash(Vec<u32>),
    Take(u32, u32),
    /// Everything that fits into the bag.
    Empty,
    Upgrade,
}

/// A box as somebody who may open it finds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Inside {
    pub locker: Locker,
    /// Each item once, by number.
    pub goods: Vec<(u32, u64)>,
    /// Stacks, which is what the places are for.
    pub used: usize,
}

pub(super) fn called(raw: u32, count: u64) -> String {
    let name = blocks::name(raw).unwrap_or("item".into());
    format!("{count} {name}")
}

fn page(raw: u32, inside: &Inside, find: &str, page: usize, now: u64) -> ComfortResult<Dialog> {
    let words: Vec<_> = find.split_whitespace().map(str::to_lowercase).collect();
    let fits = |raw: u32| {
        let name = blocks::name(raw).unwrap_or_default().to_lowercase();
        words.iter().all(|w| name.contains(w.as_str()))
    };
    let all: Vec<_> = inside.goods.iter().filter(|g| fits(g.0)).collect();
    let pages = all.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let most = places(raw);
    let mut new = card(
        "card.locker",
        &blocks::name(raw).unwrap_or("Box".into()),
        raw,
    )?
    .text(format!("{} of {most} places are taken.", inside.used));
    if raw == VAULT {
        new = new.text("Only the owner of this world can open it.");
    }
    if inside.used >= most {
        new = new.notice(NoticeKind::Warning, "It is full.");
    }
    if inside.goods.is_empty() {
        new = new.text("Use an item from your backpack on it to put that in.");
    } else if all.is_empty() {
        new = new.text("Nothing in here has that name.");
    } else {
        new = new.text("Press an item to take some of it.");
    }
    for (raw, count) in all.iter().skip(page * ROWS).take(ROWS) {
        let (key, label) = (format!("take.{raw}"), called(*raw, *count));
        new = new.push_button(Button::new(&key, label, ButtonKind::Action).icon(item(*raw)?));
    }
    if page + 1 < pages {
        let label = format!("Next page, {} of {pages}", page + 2);
        new = new.push_button(act("next", &label, Tone::Plain));
    }
    if page > 0 {
        new = new.push_button(act("previous", "Previous page", Tone::Plain));
    }
    if inside.goods.len() > ROWS || !find.is_empty() {
        let field = Input::text("find", "Name of an item", FIND).with_text(find);
        new = new
            .field(field)
            .push_button(Button::new("search", "Search", ButtonKind::Submit));
    }
    if !inside.goods.is_empty() {
        new = new
            .spacer()
            .push_button(act("stash", "Put in more of what is here", Tone::Primary))
            .push_button(act("empty", "Take everything that fits", Tone::Plain));
    }
    if let Some((next, gems)) = upgrade(raw) {
        let label = format!("Upgrade to {} places for {gems} gems", places(next));
        new = new
            .spacer()
            .push_button(act("upgrade", &label, Tone::Plain));
    }
    if !inside.locker.moves.is_empty() {
        let row = |m: &Move| {
            let ago = format::duration(now.saturating_sub(m.at));
            let did = if m.put { "put in" } else { "took" };
            format!("{} {did} {}, {ago} ago", m.name, m.what)
        };
        new = new
            .spacer()
            .header("Last moves")
            .list(inside.locker.moves.iter().rev().map(row));
    }
    new.close_button("Close").build()
}

/// How many to put in, or to take out.
fn amount(raw: u32, most: u32, put: bool) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("this".into());
    let (title, label, button) = match put {
        true => ("Store", "How many to put in?", "Put in"),
        false => ("Take", "How many to take?", "Take"),
    };
    card("card.store", &format!("{title} {name}"), raw)?
        .number("count", label, most.into(), 1, most.into())
        .push_button(Button::new("move", button, ButtonKind::Submit).tone(Tone::Primary))
        .close_button("Cancel")
        .build()
}

impl Connections {
    /// Shows what is in a box, to whoever may open it.
    pub(super) async fn open_locker(
        &mut self,
        slot: usize,
        account: AccountId,
        place: Sign,
        find: String,
        at: usize,
    ) -> ComfortResult<()> {
        let there = (place.place, place.raw);
        let inside = self.ledger.inside(account, &place.world, there).await?;
        let dialog = page(place.raw, &inside, &find, at, ledger::now_ms());
        self.show_card(slot, dialog, View::Locker(place, find, at));
        Ok(())
    }

    /// Somebody uses an item on a box.
    pub(super) async fn ask_to_store(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        raw: u32,
    ) -> ComfortResult<()> {
        let there = (place.place, place.raw);
        self.ledger.inside(account, &place.world, there).await?;
        let held = self.held(state, slot, raw).max(1);
        self.show_card(slot, amount(raw, held, true), View::Storing(place, raw));
        Ok(())
    }

    /// A button on the page of a box.
    pub(super) async fn answer_locker(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, find, at): (Sign, String, usize),
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        let act = match action {
            "next" => return self.open_locker(slot, account, place, find, at + 1).await,
            "previous" => {
                let at = at.saturating_sub(1);
                return self.open_locker(slot, account, place, find, at).await;
            }
            "search" => {
                let find = values.text("find").unwrap_or("").trim().to_owned();
                return self.open_locker(slot, account, place, find, 0).await;
            }
            "stash" => {
                let worn = self.worn[slot].iter().map(|raw| u32::from(*raw));
                Act::Stash(worn.filter(|raw| *raw != 0).collect())
            }
            "empty" => Act::Empty,
            "upgrade" => Act::Upgrade,
            _ => {
                let raw = action.strip_prefix("take.").and_then(|n| n.parse().ok());
                let Some(raw) = raw else {
                    return Ok(());
                };
                let there = (place.place, place.raw);
                let inside = self.ledger.inside(account, &place.world, there).await?;
                let count = inside.goods.iter().find(|g| g.0 == raw).map_or(0, |g| g.1);
                let room = ledger::CAPACITY.saturating_sub(self.held(state, slot, raw));
                let most = count.min(room.into()) as u32;
                if most == 0 {
                    return Err(ComfortError::conflict(match count {
                        0 => "It is gone.",
                        _ => "You don't have room to pick that up!",
                    }));
                }
                self.show_card(slot, amount(raw, most, false), View::Taking(place, raw));
                return Ok(());
            }
        };
        self.change_locker(state, slot, account, place, act).await
    }

    pub(super) async fn change_locker(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        act: Act,
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        // What was offered in a trade must not vanish from the bag meanwhile.
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let who = (account, self.name_of(slot));
        let at = (place.place, place.raw);
        let stored = self.ledger.store_later(who, &place.world, at, act).await?;
        let (x, y) = place.place;
        if let Some(map) = state.worlds.get_mut(&place.world) {
            map.set_tile(x, y, stored.cell)?;
        }
        self.sync(state, account).await?;
        let raw = stored.cell.fg_raw;
        // Nobody sees from outside what is in there, so only another level is told to all.
        let tile = (raw != place.raw).then(|| tools::Change::Tile {
            world: place.world.clone(),
            place: place.place,
            frame: {
                let there = signs::attachment(raw, &Words::Locker(Locker::default()));
                tools::tile_frame(x, y, stored.cell, Some(&there))
            },
            experience: 0,
            seen: Vec::new(),
        });
        let purse = tools::Change::Purse(self.shops[slot].credits);
        let all = [purse, tools::Change::Bag(stored.answer)];
        let all = tile.into_iter().chain(all);
        self.unconfirmed
            .extend(all.map(|change| tools::Unconfirmed {
                ticket: stored.ticket,
                account,
                change,
            }));
        // Most who move one thing move another.
        let place = Sign { raw, ..place };
        self.open_locker(slot, account, place, String::new(), 0)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn shown(raw: u32, inside: &Inside, find: &str, at: usize) -> String {
        let dialog = page(raw, inside, find, at, 60_000).unwrap();
        NativeRenderer.render(&dialog, "t").unwrap()
    }

    #[test]
    fn levels_lead_to_the_next_one_and_cost_the_difference() {
        assert_eq!(upgrade(6286), Some((6288, 100)));
        assert_eq!(upgrade(6288), Some((6290, 200)));
        assert_eq!(
            (upgrade(6290), upgrade(VAULT), upgrade(2)),
            (None, None, None)
        );
        assert_eq!((places(6290), places(VAULT), places(2)), (90, 20, 0));
        assert!(BOXES.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn a_page_shows_ten_items_and_the_search_finds_the_others() {
        // The first blocks of the table that every build knows.
        let goods = blocks::BLOCKS.iter().take(23).map(|b| (b.id.into(), 7));
        let mut inside = Inside {
            goods: goods.collect(),
            used: 23,
            ..Inside::default()
        };
        let first = shown(6288, &inside, "", 0);
        assert_eq!(first.matches("take.").count(), ROWS);
        assert!(first.contains("23 of 40") && first.contains("Next page, 2 of 3"));
        assert!(first.contains("7 Cave Background") && !first.contains("previous"));
        let last = shown(6288, &inside, "", 9);
        assert_eq!(last.matches("take.").count(), 3);
        assert!(last.contains("previous") && !last.contains("|next|"));
        let found = shown(6288, &inside, "WOODEN back", 0);
        assert_eq!(found.matches("take.").count(), 1, "{found}");
        assert!(shown(6288, &inside, "xyz", 0).contains("Nothing in here has that name"));
        inside.used = 40;
        assert!(shown(6288, &inside, "", 0).contains("It is full"));
        inside.locker = Locker::default().after("Bravo", false, "3 Dirt".into(), 0);
        assert!(shown(6288, &inside, "", 0).contains("Bravo took 3 Dirt"));
        let empty = shown(VAULT, &Inside::default(), "", 0);
        assert!(empty.contains("Only the owner of this world"));
        assert!(!empty.contains("stash") && !empty.contains("upgrade"));
    }

    #[test]
    fn a_box_remembers_ten_moves_and_a_copy_is_empty() {
        let mut locker = Locker::default();
        for n in 0..15 {
            locker = locker.after("A", true, called(2, n), n);
        }
        assert_eq!((locker.moves.len(), locker.moves[0].at), (MOVES, 5));
        let same = (0..MOVES).fold(locker.clone(), |l, _| l.after("A", true, called(2, 1), 9));
        assert_ne!(same.after("A", true, called(2, 1), 9), same);
        let mut detail = Words::Locker(locker.clone()).detail();
        assert_eq!(Words::read(&detail), Some(Words::Locker(locker.clone())));
        detail.container = crate::base::ContainerId::new(5);
        locker.full = true;
        assert_eq!(Words::read(&detail), Some(Words::Locker(locker.clone())));
        // Clients wait for these bytes, or they take the next tiles for them.
        let there = |raw| signs::attachment(raw, &Words::Locker(locker.clone()));
        assert_eq!(there(6286), (0x0001_0000, vec![54, 0, 0]));
        assert_eq!(there(VAULT), (0x0001_0000, vec![74]));
    }
}
