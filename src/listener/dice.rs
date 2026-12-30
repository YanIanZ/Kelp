//! Dice and the block for rock, paper, scissors. A punch throws, the server draws, and the last
//! throws stay readable, so that nobody can claim another number. Nothing can be staked.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, Tone, Values};
use crate::text::format::duration;
use serde::{Deserialize, Serialize};

/// The block for rock, paper, scissors. The other one of its kind has six numbers.
pub(super) const ROSHAMBO: u32 = 1300;
/// In the order in which clients draw them.
const HANDS: [&str; 3] = ["Rock", "Paper", "Scissors"];
/// Milliseconds between two throws. Punches in between damage the block.
const PAUSE: u64 = 2_000;
/// Milliseconds in which another hand answers the last one.
const DUEL: u64 = 30_000;
/// Throws that can be read afterwards.
const KEPT: usize = 10;
/// Players in one contest.
const PLAYERS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Throw {
    pub by: AccountId,
    /// At the time of the throw.
    pub name: String,
    /// Counted from zero.
    pub face: u8,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Dice {
    /// Rock, paper, scissors instead of numbers.
    pub hands: bool,
    /// Whether everyone may throw, or only those who look after it.
    pub open: bool,
    /// The oldest first.
    pub throws: Vec<Throw>,
    /// The first throw of each player since a contest began.
    pub contest: Option<Vec<Throw>>,
}

/// What somebody does with it. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Throw(Throw),
    Start,
    End,
    Open(bool),
}

impl Dice {
    pub fn new(hands: bool) -> Self {
        Self {
            hands,
            open: true,
            throws: Vec::new(),
            contest: None,
        }
    }
    pub fn faces(raw: u32) -> u64 {
        if raw == ROSHAMBO {
            HANDS.len() as u64
        } else {
            6
        }
    }
    /// What clients draw.
    pub fn face(&self) -> u8 {
        self.throws.last().map_or(0, |t| t.face)
    }
    fn called(&self, face: u8) -> String {
        match HANDS.get(usize::from(face)).filter(|_| self.hands) {
            Some(hand) => (*hand).into(),
            None => (face + 1).to_string(),
        }
    }
    /// After something was done by `account`, who `manages` it or not.
    pub fn after(&self, account: AccountId, manages: bool, act: &Act) -> ComfortResult<Self> {
        let mut next = self.clone();
        if !manages && !matches!(act, Act::Throw(_)) {
            return Err(ComfortError::forbidden("no rights for this here"));
        }
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        match act {
            Act::Throw(throw) => {
                if !manages && !self.open {
                    return refuse("Only those who build here can throw it.");
                }
                // A clock that was set back must not stop it.
                let since = |t: &Throw| throw.at.checked_sub(t.at);
                if self
                    .throws
                    .last()
                    .and_then(since)
                    .is_some_and(|ms| ms < PAUSE)
                {
                    return refuse("It is still rolling.");
                }
                if let Some(all) = &mut next.contest {
                    if all.iter().any(|t| t.by == account) {
                        return refuse("You had your throw in this contest.");
                    }
                    if all.len() >= PLAYERS {
                        return refuse("This contest is full.");
                    }
                    all.push(throw.clone());
                }
                next.throws.push(throw.clone());
                let more = next.throws.len().saturating_sub(KEPT);
                next.throws.drain(..more);
            }
            Act::Start if self.hands => {
                return refuse("Hands are for two players. Answer each other's throws.");
            }
            Act::Start if self.contest.is_some() => return refuse("A contest is running already."),
            Act::Start => next.contest = Some(Vec::new()),
            Act::End if self.contest.is_none() => return refuse("The contest is over already."),
            Act::End => next.contest = None,
            Act::Open(open) => next.open = *open,
        }
        Ok(next)
    }
    /// The best first, and whoever was earlier among equals.
    fn standings(&self) -> Vec<&Throw> {
        let mut all: Vec<_> = self.contest.iter().flatten().collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.face));
        all
    }
    /// How a contest ends, for everyone in the world.
    fn result(&self) -> String {
        let all = self.standings();
        let Some(best) = all.first() else {
            return "The contest is over. Nobody took part.".into();
        };
        let winners: Vec<_> = all.iter().filter(|t| t.face == best.face).collect();
        let names: Vec<_> = winners.iter().map(|t| t.name.as_str()).collect();
        let number = self.called(best.face);
        match names.as_slice() {
            [one] => format!("The contest is over. {one} wins with a {number}!"),
            [most @ .., last] => format!(
                "The contest is over. {} and {last} share the win with a {number}!",
                most.join(", ")
            ),
            [] => String::new(),
        }
    }
    /// The hand that the last one of these throws answers, if somebody else showed it just before.
    fn duel(&self) -> Option<(&Throw, &Throw)> {
        let [.., first, second] = self.throws.as_slice() else {
            return None;
        };
        let quick = second.at.checked_sub(first.at).is_some_and(|ms| ms <= DUEL);
        (self.hands && quick && first.by != second.by).then_some((first, second))
    }
    /// What the last throw tells whoever made it, and somebody else who has to know.
    fn told(&self) -> Option<(String, Option<(AccountId, String)>)> {
        let last = self.throws.last()?;
        let what = self.called(last.face);
        if !self.hands {
            let mut text = format!("You rolled a {what}.");
            if let Some(best) = self.standings().first() {
                let best = (&best.name, self.called(best.face));
                text += &format!(" The best of this contest is {} by {}.", best.1, best.0);
            }
            return Some((text, None));
        }
        let Some((first, second)) = self.duel() else {
            let text = format!("You show {what}. Who answers within 30 seconds?");
            return Some((text, None));
        };
        // Each hand beats the one before it, and rock beats scissors.
        let (won, lost) = match (3 + second.face - first.face) % 3 {
            0 => ("A draw!", "A draw!"),
            1 => ("You win!", "You lose!"),
            _ => ("You lose!", "You win!"),
        };
        let theirs = self.called(first.face);
        Some((
            format!("You show {what} against {theirs} of {}. {won}", first.name),
            Some((
                first.by,
                format!("{} answers your {theirs} with {what}. {lost}", second.name),
            )),
        ))
    }
}

fn page(raw: u32, dice: &Dice, manages: bool, now: u64) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Dice Block".into());
    let icon = item(raw)?;
    let how = match dice.hands {
        true => "Punch it to show a hand. Whoever answers within 30 seconds plays against you.",
        false => "Punch it to roll. The server draws every number.",
    };
    let row = |t: &Throw| format!("{}: {}", t.name, dice.called(t.face));
    let new = card("card.dice", &name, raw)?
        .text(how)
        .when(!dice.open, |d| {
            d.text("Only those who build here can throw it.")
        });
    let new = match &dice.contest {
        Some(all) => {
            let new = new
                .spacer()
                .header(format!("Contest, {} players", all.len()))
                .text("Everyone has one throw. The highest number wins.");
            let best = dice.standings();
            new.each(&best[..best.len().min(KEPT)], |d, t| d.entry(icon, row(t)))
        }
        None => new,
    };
    let new = new.spacer().header("Last throws");
    let new = new
        .when(dice.throws.is_empty(), |d| d.text("Nobody has thrown yet."))
        .each(dice.throws.iter().rev(), |d, t| {
            let ago = duration(now.saturating_sub(t.at) / 1000 * 1000);
            d.entry(icon, format!("{}, {ago} ago", row(t)))
        });
    new.when(manages, |d| {
        let d = d.spacer().header("Owner Options");
        let d = match (&dice.contest, dice.hands) {
            (_, true) => d,
            (None, _) => d.push_button(act("start", "Start a contest", Tone::Primary)),
            (Some(_), _) => d.push_button(act("end", "End the contest", Tone::Danger)),
        };
        let save = Button::new("save", "Save", ButtonKind::Submit).tone(Tone::Primary);
        d.toggle("open", "Everyone may throw", dice.open)
            .push_button(save)
    })
    .close_button("Close")
    .build()
}

/// Throws, and lets everyone know once it is stored.
pub(super) async fn throw(
    ledger: &ledger::Ledger,
    unconfirmed: &mut Vec<tools::Unconfirmed>,
    place: Sign,
    throw: Throw,
    player: PlayerId,
) -> ComfortResult<()> {
    let account = throw.by;
    let roll = cracks::roll(player, place.place, throw.face).to_vec();
    let act = Act::Throw(throw);
    change(ledger, unconfirmed, account, place, act, Some(roll)).await
}

async fn change(
    ledger: &ledger::Ledger,
    unconfirmed: &mut Vec<tools::Unconfirmed>,
    account: AccountId,
    Sign { world, place, raw }: Sign,
    act: Act,
    roll: Option<Vec<u8>>,
) -> ComfortResult<()> {
    let changed = ledger.dice_later(account, &world, (place, raw), &act);
    let Some((cell, ticket, old, new)) = changed.await? else {
        return Ok(());
    };
    let news = |text| tools::Change::News {
        world: world.clone(),
        text,
    };
    let name = blocks::name(raw).unwrap_or("Dice Block".into());
    let mut changes = match act {
        Act::Throw(_) => match new.told() {
            Some((answer, tell)) => vec![tools::Change::Rights(tools::Rights {
                world: world.clone(),
                listed: None,
                owner: None,
                tell,
                answer,
            })],
            None => Vec::new(),
        },
        Act::Start => vec![news(format!(
            "A contest begins at the {name}! Punch it once. The highest number wins."
        ))],
        Act::End => vec![news(old.result())],
        Act::Open(_) => vec![tools::Change::Answer("Saved.".into())],
    };
    let there = signs::attachment(raw, &Words::Dice(new));
    changes.insert(
        0,
        tools::Change::Tile {
            world,
            place,
            // Clients turn the dice by themselves. Whoever enters later gets the tile.
            frame: roll.unwrap_or_else(|| tools::tile_frame(place.0, place.1, cell, Some(&there))),
            experience: 0,
            seen: Vec::new(),
        },
    );
    unconfirmed.extend(changes.into_iter().map(|change| tools::Unconfirmed {
        ticket,
        account,
        change,
    }));
    Ok(())
}

impl Connections {
    pub(super) fn show_dice(&mut self, slot: usize, place: Sign, dice: &Dice, manages: bool) {
        let dialog = page(place.raw, dice, manages, ledger::now_ms());
        self.show_card(slot, dialog, View::Dice(place));
    }

    /// A button on the page of a dice. All that was true when it was opened is checked again.
    pub(super) async fn answer_dice(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        let act = match action {
            "start" => Act::Start,
            "end" => Act::End,
            "save" => Act::Open(values.toggle("open").unwrap_or(false)),
            _ => return Ok(()),
        };
        let away = || ComfortError::conflict("You are too far away.");
        let (player, here) = self.here(state, slot).ok_or_else(away)?;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        if here != place.world || !building::within_reach(body, place.place.0, place.place.1) {
            return Err(away());
        }
        // Everyone in the world hears of it, like of something that is said.
        if act == Act::Start {
            self.hub.may_write(account, ledger::now_ms())?;
        }
        change(
            &self.ledger,
            &mut self.unconfirmed,
            account,
            place,
            act,
            None,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn thrown(by: u64, face: u8, at: u64) -> Act {
        Act::Throw(Throw {
            by: who(by),
            name: format!("P{by}"),
            face,
            at,
        })
    }
    fn play(dice: &Dice, by: u64, face: u8, at: u64) -> ComfortResult<Dice> {
        dice.after(who(by), by == 1, &thrown(by, face, at))
    }

    #[test]
    fn throws_need_a_pause_and_only_the_last_ones_are_kept() {
        let mut dice = Dice::new(false);
        assert_eq!(dice.face(), 0);
        for n in 0..12 {
            dice = play(&dice, 2, (n % 6) as u8, 10_000 + n * PAUSE).unwrap();
        }
        assert_eq!((dice.throws.len(), dice.face()), (KEPT, 5));
        let last = dice.throws[KEPT - 1].at;
        assert!(play(&dice, 1, 0, last + PAUSE - 1).is_err());
        // The clock was set back.
        assert!(play(&dice, 1, 0, 5).is_ok());
        for act in [Act::Start, Act::End, Act::Open(false)] {
            let refused = dice.after(who(2), false, &act).unwrap_err();
            assert_eq!(refused.kind(), ErrorKind::Forbidden);
        }
        dice = dice.after(who(1), true, &Act::Open(false)).unwrap();
        assert!(play(&dice, 2, 0, last + PAUSE).is_err());
        assert!(play(&dice, 1, 0, last + PAUSE).is_ok());
        let words = Words::Dice(dice);
        assert_eq!(Words::read(&words.detail()), Some(words.clone()));
        assert_eq!(signs::attachment(456, &words), (0x0001_0000, vec![8, 5]));
        // As a punch, but with a face and without damage.
        let roll = cracks::roll(PlayerId::new(3).unwrap(), (9, 7), 5);
        assert_eq!((roll[4], roll[7], roll[8]), (8, 5, 3));
        assert_eq!((&roll[24..28], roll[48], roll[52]), (&[0; 4][..], 9, 7));
    }

    #[test]
    fn everyone_has_one_throw_in_a_contest_and_equals_share_it() {
        let idle = Dice::new(false);
        assert!(idle.after(who(1), true, &Act::End).is_err());
        let mut dice = idle.after(who(1), true, &Act::Start).unwrap();
        assert!(dice.after(who(1), true, &Act::Start).is_err());
        assert!(dice.result().contains("Nobody"));
        for (by, face) in [(2, 3), (3, 5), (1, 0)] {
            dice = play(&dice, by, face, by * 10_000).unwrap();
            assert!(play(&dice, by, 5, 90_000).is_err());
        }
        assert_eq!(dice.result(), "The contest is over. P3 wins with a 6!");
        let (told, other) = dice.told().unwrap();
        assert!(told.contains("a 1.") && told.contains("6 by P3") && other.is_none());
        dice = play(&dice, 4, 5, 90_000).unwrap();
        assert!(dice.result().contains("P3 and P4 share the win with a 6"));
        // Later throws do not push anybody out of a contest.
        for n in 5..=PLAYERS as u64 {
            dice = play(&dice, n, 0, n * 100_000).unwrap();
        }
        assert!(play(&dice, 99, 5, 99_000_000).is_err());
        assert!(dice.result().contains("P3 and P4"));
        let over = dice.after(who(1), true, &Act::End).unwrap();
        assert!(over.contest.is_none() && play(&over, 2, 1, 99_000_000).is_ok());
        assert!(Dice::new(true).after(who(1), true, &Act::Start).is_err());
    }

    #[test]
    fn a_hand_beats_the_one_before_it() {
        let wins = |first, second, later| {
            let one = play(&Dice::new(true), 2, first, 10_000).unwrap();
            let two = play(&one, 3, second, 10_000 + later).unwrap();
            two.told().unwrap()
        };
        for (first, second, won) in [(0, 1, true), (1, 2, true), (2, 0, true), (1, 0, false)] {
            let (mine, theirs) = wins(first, second, PAUSE);
            let (to, theirs) = theirs.unwrap();
            assert_eq!((mine.contains("You win"), to), (won, who(2)), "{mine}");
            assert_eq!(theirs.contains("You lose"), won, "{theirs}");
        }
        assert!(wins(1, 1, PAUSE).0.contains("A draw"));
        assert!(wins(0, 1, DUEL + 1).1.is_none());
        // Nobody plays against themselves.
        let one = play(&Dice::new(true), 2, 0, 10_000).unwrap();
        let two = play(&one, 2, 1, 20_000).unwrap();
        assert!(two.told().unwrap().1.is_none());
    }

    #[test]
    fn the_page_shows_throws_to_all_and_options_to_the_owner() {
        let shown = |dice: &Dice, manages| {
            let dialog = page(456, dice, manages, 70_000).unwrap();
            NativeRenderer.render(&dialog, "t").unwrap()
        };
        let dice = play(&Dice::new(false), 2, 3, 10_000).unwrap();
        let (own, other) = (shown(&dice, true), shown(&dice, false));
        assert!(other.contains("P2: 4, 1m ago"), "{other}");
        assert!(
            !other.contains("Owner") && !other.contains("start"),
            "{other}"
        );
        assert!(
            own.contains("start") && own.contains("add_checkbox|open|"),
            "{own}"
        );
        let contest = dice.after(who(1), true, &Act::Start).unwrap();
        assert!(shown(&contest, false).contains("Contest, 0 players"));
        assert!(shown(&contest, true).contains("End the contest"));
        assert!(!shown(&Dice::new(true), true).contains("contest"));
    }
}
