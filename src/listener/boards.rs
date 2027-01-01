//! Bulletin boards and mailboxes. Everyone may add something, and only those who may change
//! objects read letters and clean up. What was posted belongs to the tile, like the text of a sign.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, DialogBuilder, DialogTheme, Input, Tone, Values};
use crate::text::{RichText, TextColor, TextRules};
use serde::{Deserialize, Serialize};

/// Letters in a mailbox. One more is refused.
const LETTERS: usize = 20;
/// Posts on a board. One more takes the place of the oldest.
const POSTS: usize = 21;
/// Of one player in the same place, unless they look after it.
const EACH: usize = 3;
/// The form also changes settings, so an empty text is refused later.
const FIELD: TextRules = TextRules::line(0, 99);
const TEXT: TextRules = TextRules::line(3, 99);
/// The picture beside a post.
const LETTER: u32 = 660;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Post {
    pub by: AccountId,
    /// At the time of writing.
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Board {
    /// A mailbox, whose letters are not for everyone.
    pub mail: bool,
    /// Whether everyone may add something. Mailboxes always are.
    pub open: bool,
    pub nameless: bool,
    /// The oldest first.
    pub posts: Vec<Post>,
}

/// What somebody does with a board. It is applied to what is there by then, so that a page
/// that was open for a while cannot undo what others wrote.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Add(Post),
    Remove(Post),
    Clear,
    Set { open: bool, nameless: bool },
}

impl Board {
    pub fn new(mail: bool) -> Self {
        Self {
            mail,
            open: true,
            nameless: false,
            posts: Vec::new(),
        }
    }
    fn of(&self, account: AccountId) -> usize {
        self.posts.iter().filter(|p| p.by == account).count()
    }
    /// Why somebody cannot add anything, if so.
    fn refusal(&self, account: AccountId, manages: bool) -> Option<&'static str> {
        if self.mail && self.posts.len() >= LETTERS {
            return Some("This mailbox already has 20 letters in it. Try again later.");
        }
        if manages {
            return None;
        }
        match (self.mail, self.of(account) >= EACH) {
            (false, _) if !self.open => Some("Only the owner can add to this."),
            (true, true) => {
                Some("You've already crammed 3 of your letters into the mailbox, better wait.")
            }
            (false, true) => Some("You already have 3 posts up, take a break!"),
            _ => None,
        }
    }
    /// The board after something was done by `account`, who `manages` it or not.
    pub fn after(&self, account: AccountId, manages: bool, act: &Act) -> ComfortResult<Self> {
        let mut next = self.clone();
        if !manages && !matches!(act, Act::Add(_)) {
            return Err(ComfortError::forbidden("no rights for this here"));
        }
        match act {
            Act::Add(post) => {
                if let Some(why) = self.refusal(account, manages) {
                    return Err(ComfortError::conflict(why));
                }
                TEXT.check(&post.text).map_err(|_| {
                    ComfortError::validation("That's not interesting enough to post.")
                })?;
                let full = next.posts.len() + 1;
                next.posts.drain(..full.saturating_sub(POSTS));
                next.posts.push(post.clone());
            }
            Act::Remove(post) => {
                let at = next.posts.iter().position(|p| p == post);
                next.posts
                    .remove(at.ok_or_else(|| ComfortError::conflict("It is gone already."))?);
            }
            Act::Clear => next.posts.clear(),
            Act::Set { open, nameless } if !self.mail => {
                (next.open, next.nameless) = (*open, *nameless);
            }
            Act::Set { .. } => {
                return Err(ComfortError::validation("A mailbox has no settings."));
            }
        }
        Ok(next)
    }
    /// What a punch tells everyone.
    pub fn count(&self, name: &str) -> Option<String> {
        let n = self.posts.len();
        (self.mail && n > 0).then(|| format!("There are {n} letter(s) in the {name}."))
    }
    fn line(&self, post: &Post) -> RichText {
        let text = |t: RichText| t.colored(post.text.clone(), TextColor::Green);
        match (self.mail, self.nameless) {
            (true, _) => RichText::default()
                .colored(format!("\"{}\"", post.text), TextColor::White)
                .text(format!(" - {}", post.name)),
            (false, true) => text(RichText::default()),
            (false, false) => text(RichText::new(format!("{}: ", post.name))),
        }
    }
}

fn page(raw: u32, board: &Board, account: AccountId, manages: bool) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Bulletin Board".into());
    let letter = item(LETTER)?;
    let submit =
        |key: &str, label: &str| Button::new(key, label, ButtonKind::Submit).tone(Tone::Primary);
    let empty = board.posts.is_empty();
    let write = |d: DialogBuilder, ask: &str, send: &str| match board.refusal(account, manages) {
        Some(_) if !board.mail && !board.open => d,
        Some(why) => d.text(why),
        None => d
            .field(Input::text("text", ask, FIELD))
            .push_button(submit("post", send)),
    };
    let new = card("card.board", &name, raw)?;
    let new = match (board.mail, manages) {
        (true, false) => write(new, "Want to leave a message for the owner?", "Send Letter"),
        (true, true) => {
            let new = match empty {
                true => new.text("Your mailbox is currently empty."),
                false => new
                    .text(format!("You have {} letters:", board.posts.len()))
                    .each(&board.posts, |d, p| d.entry(letter, board.line(p)))
                    .spacer()
                    .push_button(act("clear", "Empty Mailbox", Tone::Danger)),
            };
            write(new, "Write a letter to yourself?", "Send Letter")
        }
        (false, _) => {
            let mut new = new.when(empty, |d| d.text(format!("The {name} is empty.")));
            for (i, post) in board.posts.iter().enumerate() {
                let line = board.line(post);
                new = match manages {
                    true => {
                        let key = format!("remove.{i}");
                        let button = Button::new(&key, line, ButtonKind::Action);
                        new.push_button(button.icon(letter))
                    }
                    false => new.entry(letter, line),
                };
            }
            let new = write(new.spacer(), "Add to conversation?", "Add");
            new.when(manages, |d| {
                d.spacer()
                    .text(RichText::default().colored("Owner Options", TextColor::White))
                    .when(!empty, |d| {
                        d.text("To remove an individual comment, press the icon to the left of it.")
                            .push_button(act("clear", "Clear Board", Tone::Danger))
                    })
                    .toggle("open", "Public can add", board.open)
                    .toggle("nameless", "Hide names", board.nameless)
                    .push_button(submit("save", "OK").by_default())
            })
        }
    };
    new.close_button("Cancel").build()
}

fn question(raw: u32, post: &Post) -> ComfortResult<Dialog> {
    let title = RichText::new("Remove \"")
        .colored(&post.text, TextColor::White)
        .text("\" from your board?");
    Dialog::new("card.unpost")
        .title(title)
        .icon(item(raw)?)
        .theme(DialogTheme::CLIENT)
        .push_button(Button::new("remove", "OK", ButtonKind::Action).by_default())
        .close_button("Cancel")
        .build()
}

impl Connections {
    pub(super) fn show_board(
        &mut self,
        slot: usize,
        account: AccountId,
        place: Sign,
        board: Board,
        manages: bool,
    ) {
        let dialog = page(place.raw, &board, account, manages);
        self.show_card(slot, dialog, View::Board(place, board));
    }

    /// A button on the page of a board.
    pub(super) async fn answer_board(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        (place, board): (Sign, Board),
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        let act = match action {
            "post" => Act::Add(Post {
                by: account,
                name: self.native_names[slot].clone().unwrap_or_default(),
                text: values.text("text").unwrap_or("").trim().to_owned(),
            }),
            "save" => Act::Set {
                open: values.toggle("open").unwrap_or(false),
                nameless: values.toggle("nameless").unwrap_or(false),
            },
            "clear" => Act::Clear,
            _ => {
                let n = action.strip_prefix("remove.").and_then(|n| n.parse().ok());
                if let Some(post) = n.and_then(|n: usize| board.posts.get(n)) {
                    let dialog = question(place.raw, post);
                    self.show_card(slot, dialog, View::Unpost(place, post.clone()));
                }
                return Ok(());
            }
        };
        self.change_board(state, slot, account, place, act).await
    }

    /// All that was true when the page was opened is checked again.
    pub(super) async fn change_board(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        Sign { world, place, raw }: Sign,
        act: Act,
    ) -> ComfortResult<()> {
        let away = || ComfortError::conflict("You are too far away.");
        let (player, here) = self.here(state, slot).ok_or_else(away)?;
        let (x, y) = place;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        if here != world || !building::within_reach(body, x, y) {
            return Err(away());
        }
        if matches!(act, Act::Add(_)) {
            self.hub.may_write(account, ledger::now_ms())?;
        }
        let changed = self.ledger.board_later(account, &world, (place, raw), &act);
        let Some((cell, ticket, board)) = changed.await? else {
            return Ok(());
        };
        let name = blocks::name(raw).unwrap_or("Mailbox".into());
        let told = match (&act, board.mail) {
            (Act::Add(_), true) => format!("You place your letter in the {name}."),
            (Act::Add(_), false) => "Bulletin posted.".into(),
            (Act::Clear, true) => "Mailbox emptied.".into(),
            (Act::Clear, false) => "Text cleared.".into(),
            (Act::Remove(_), _) => "Bulletin removed.".into(),
            (Act::Set { .. }, _) => "Saved.".into(),
        };
        let there = signs::attachment(raw, &Words::Board(board));
        let tile = tools::Change::Tile {
            world,
            place,
            frame: tools::tile_frame(x, y, cell, Some(&there)),
            experience: 0,
            seen: Vec::new(),
        };
        for change in [tile, tools::Change::Answer(told)] {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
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
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    fn post(by: u64, text: &str) -> Act {
        Act::Add(Post {
            by: who(by),
            name: format!("P{by}"),
            text: text.into(),
        })
    }
    fn shown(board: &Board, by: u64, manages: bool) -> String {
        let dialog = page(658, board, who(by), manages).unwrap();
        NativeRenderer.render(&dialog, "t").unwrap()
    }

    #[test]
    fn boards_drop_the_oldest_and_mailboxes_refuse_more() {
        let owner = who(1);
        for mail in [true, false] {
            let mut board = Board::new(mail);
            for n in 0..3 {
                board = board
                    .after(who(2), false, &post(2, &format!("no {n}")))
                    .unwrap();
            }
            assert!(board.after(who(2), false, &post(2, "a fourth")).is_err());
            assert!(board.after(who(3), false, &post(3, "hi")).is_err(), "short");
            assert!(board
                .after(who(3), false, &post(3, &"x".repeat(100)))
                .is_err());
            // Only the owner may do anything else.
            let set = Act::Set {
                open: false,
                nameless: true,
            };
            for act in [Act::Clear, Act::Remove(board.posts[0].clone()), set.clone()] {
                let refused = board.after(who(2), false, &act).unwrap_err();
                assert_eq!(refused.kind(), ErrorKind::Forbidden);
            }
            for n in board.posts.len()..LETTERS {
                board = board
                    .after(owner, true, &post(1, &format!("no {n}")))
                    .unwrap();
            }
            let more = [post(1, "one more"), post(1, "and one")];
            if mail {
                assert!(board.after(owner, true, &more[0]).is_err());
                assert!(board.after(owner, true, &set).is_err());
                assert_eq!(
                    board.count("Box").unwrap(),
                    "There are 20 letter(s) in the Box."
                );
            } else {
                for act in &more {
                    board = board.after(owner, true, act).unwrap();
                }
                assert_eq!((board.posts.len(), &*board.posts[0].text), (POSTS, "no 1"));
                let gone = Act::Remove(board.posts[3].clone());
                board = board.after(owner, true, &gone).unwrap();
                assert!(board.after(owner, true, &gone).is_err());
                board = board.after(owner, true, &set).unwrap();
                assert!(board.after(who(4), false, &post(4, "closed")).is_err());
                assert!(board.after(owner, true, &post(1, "not for me")).is_ok());
                assert_eq!(board.count("Board"), None);
            }
            assert!(board
                .after(owner, true, &Act::Clear)
                .unwrap()
                .posts
                .is_empty());
            let words = Words::Board(board);
            assert_eq!(Words::read(&words.detail()), Some(words));
        }
    }

    #[test]
    fn letters_are_only_shown_to_those_who_look_after_the_mailbox() {
        let mail = Board::new(true)
            .after(who(2), false, &post(2, "se`4cret|x"))
            .unwrap();
        let (own, other) = (shown(&mail, 1, true), shown(&mail, 2, false));
        assert!(own.contains("se'4cret/x") && own.contains("P2"), "{own}");
        assert!(
            !other.contains("cret") && other.contains("add_text_input|text|"),
            "{other}"
        );
        let mut board = Board::new(false)
            .after(who(2), false, &post(2, "hello"))
            .unwrap();
        let (own, other) = (shown(&board, 1, true), shown(&board, 2, false));
        let line = "add_label_with_icon_button|small|P2: `2hello``|left|660|remove.0|";
        assert!(own.contains(line) && own.contains("Hide names"), "{own}");
        assert!(
            other.contains("P2: `2hello``") && !other.contains("remove.0"),
            "{other}"
        );
        (board.nameless, board.open) = (true, false);
        let other = shown(&board, 2, false);
        assert!(other.contains("hello") && !other.contains("P2"), "{other}");
        assert!(!other.contains("add_text_input"), "{other}");
        // Clients draw the letters in it by a flag, and always read an empty sign.
        let there = |b: Board| signs::attachment(656, &Words::Board(b));
        assert_eq!(there(mail).0, 0x0041_0000);
        assert_eq!(there(board).0, 0x0001_0000);
        let empty = there(Board::new(true));
        assert_eq!(empty, (0x0001_0000, vec![2, 0, 0, 255, 255, 255, 255]));
    }
}
