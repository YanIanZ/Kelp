//! Announcements that every world reads, for gems. The price is set aside first, the line goes
//! out a few seconds later, and only then are the gems spent. Until then the player can take it
//! back. Afterwards there is nothing to take back, because everybody has read it.
use super::hub::{person, say, Reply};
use super::menus::Sheet;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::dialogs::Tone;
use crate::logon;
use crate::text::{escape_native, TextRules};
use std::collections::BTreeMap;

pub(super) const PRICE: u64 = 25;
/// Until a paid line goes out.
const WAIT_MS: u64 = 10_000;
/// Between two lines of one player.
const PAUSE_MS: u64 = 300_000;
/// Lines that may wait at the same time.
const MOST: usize = 20;
const BODY: TextRules = TextRules::line(1, 200);
/// The item of a megaphone, for the picture on the page.
const PICTURE: u32 = 2480;

struct Line {
    account: AccountId,
    name: String,
    world: Option<WorldId>,
    text: String,
    /// When it goes out. Unknown until its price is stored.
    due: Option<u64>,
    /// Everybody read it, but the gems could not be spent yet.
    heard: bool,
}

#[derive(Default)]
pub(super) struct Announcer {
    waiting: Vec<Line>,
    /// When each player was last heard.
    last: BTreeMap<AccountId, u64>,
}

impl Announcer {
    fn ready(&mut self, account: AccountId, now: u64) -> ComfortResult<()> {
        self.last.retain(|_, at| now < *at + PAUSE_MS);
        if self.waiting.iter().any(|l| l.account == account) {
            return Err(ComfortError::conflict(
                "Your last announcement still waits.",
            ));
        }
        if let Some(at) = self.last.get(&account) {
            let left = (at + PAUSE_MS - now).div_ceil(1000);
            return Err(ComfortError::rate_limited(format!(
                "Wait {left} seconds before you announce again."
            )));
        }
        if self.waiting.len() >= MOST {
            return Err(ComfortError::limit_exceeded(
                "Many announcements wait already. Try again in a moment.",
            ));
        }
        Ok(())
    }
    /// The price is stored, or the store lost it.
    pub fn paid(&mut self, account: AccountId, kept: bool, now: u64) {
        self.waiting.retain_mut(|l| {
            if l.account == account && l.due.is_none() {
                l.due = Some(now + WAIT_MS);
                return kept;
            }
            true
        });
    }
}

impl Connections {
    /// Who would read it: everyone who is online, without those who ignore the sender.
    fn readers(&self, account: AccountId) -> u64 {
        let relations = self.hub.relations.newest();
        (0..LIMIT)
            .filter(|i| self.writers[*i].is_some_and(|who| !relations.ignores(who, account)))
            .fold(0, |mask, i| mask | 1 << i)
    }

    /// What it says, costs and reaches. Nothing is paid here.
    pub(super) fn announcement(
        &mut self,
        account: AccountId,
        text: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        self.hub.may_write(account, now)?;
        self.hub.announce.ready(account, now)?;
        let text = text.trim();
        BODY.check(text)?;
        // The player counts as a reader, but not as an audience.
        let others = self.readers(account).count_ones().saturating_sub(1);
        let sheet = Sheet::new("announce", "Announcement", PICTURE)?
            .text(text.to_owned())
            .space()
            .text(format!(
                "Costs {PRICE} gems. Other players online who read it now: {others}."
            ))
            .text(format!(
                "It goes out after {} seconds. Until then /announce-cancel gives the gems back.",
                WAIT_MS / 1000
            ))
            .types(
                "send",
                &format!("Send for {PRICE} gems"),
                Tone::Primary,
                format!("/announce-send {text}"),
            );
        Ok(Reply::Page(Box::new(sheet)))
    }

    pub(super) async fn announce(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        self.hub.may_write(account, now)?;
        self.hub.announce.ready(account, now)?;
        let text = text.trim();
        BODY.check(text)?;
        let (ticket, purse) = self.ledger.set_aside(account, PRICE).await?;
        self.hub.announce.waiting.push(Line {
            account,
            name: self.name_of(slot),
            // Where a world that is not listed is stays the secret of its owner.
            world: (self.here(state, slot))
                .map(|(_, world)| world)
                .filter(|world| !self.directory.is_unlisted(world)),
            text: text.to_owned(),
            due: None,
            heard: false,
        });
        let answer = format!(
            "Your announcement goes out in {} seconds. Type `w/announce-cancel`` to take it back.",
            WAIT_MS / 1000
        );
        self.after(ticket, account, Change::Paid);
        self.after(ticket, account, Change::Purse(purse));
        self.after(ticket, account, Change::Answer(answer));
        say("")
    }
    fn after(&mut self, ticket: u64, account: AccountId, change: Change) {
        self.unconfirmed.push(Unconfirmed {
            ticket,
            account,
            change,
        });
    }

    pub(super) async fn unannounce(&mut self, account: AccountId) -> ComfortResult<Reply> {
        let waits = |l: &Line| l.account == account && l.due.is_some() && !l.heard;
        if !self.hub.announce.waiting.iter().any(waits) {
            return Err(ComfortError::not_found(
                "No announcement of yours waits. What was sent cannot be taken back.",
            ));
        }
        self.give_back(
            account,
            "Your announcement is gone. You have your gems back.",
        )
        .await?;
        say("")
    }
    async fn give_back(&mut self, account: AccountId, why: &str) -> ComfortResult<()> {
        let (ticket, purse) = self.ledger.take_back(account, PRICE).await?;
        self.hub.announce.waiting.retain(|l| l.account != account);
        self.after(ticket, account, Change::Purse(purse));
        self.after(ticket, account, Change::Answer(why.into()));
        Ok(())
    }

    /// Sends what is due. Gems are spent after everybody read the line. A server that dies in
    /// between gives them back, which is better than taking them for nothing.
    pub(super) async fn announce_step(&mut self, now: u64) {
        let due = |l: &&Line| l.due.is_some_and(|at| at <= now);
        let all: Vec<_> = self.hub.announce.waiting.iter().filter(due).collect();
        let all: Vec<_> = all.iter().map(|l| (l.account, l.heard)).collect();
        for (account, heard) in all {
            if !heard && self.hub.may_write(account, now).is_err() {
                let why = "You may not write now, so your announcement was not sent. You have your gems back.";
                let _ = self.give_back(account, why).await;
                continue;
            }
            if !heard {
                self.send_line(account, now);
            }
            // Otherwise it is tried again in the next step.
            if self.ledger.spend_aside(account, PRICE).await.is_ok() {
                self.hub.announce.waiting.retain(|l| l.account != account);
            }
        }
    }
    fn send_line(&mut self, account: AccountId, now: u64) {
        let mask = self.readers(account);
        let Some(line) = (self.hub.announce.waiting)
            .iter_mut()
            .find(|l| l.account == account)
        else {
            return;
        };
        line.heard = true;
        let place = match &line.world {
            Some(world) => format!(" in `w{world}``"),
            None => String::new(),
        };
        let text = format!(
            "`5[Announcement]`` `w{}``{place}: `2{}``",
            person(&line.name),
            escape_native(&line.text)
        );
        self.hub.announce.last.insert(account, now);
        self.hub.push(mask, logon::console(&text));
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::who;
    use super::*;

    fn line(n: u64) -> Line {
        Line {
            account: who(n),
            name: "Alpha".into(),
            world: None,
            text: "hi".into(),
            due: None,
            heard: false,
        }
    }

    #[test]
    fn one_line_waits_for_each_player_and_heard_ones_need_a_pause() {
        let mut a = Announcer::default();
        assert!(a.ready(who(1), 0).is_ok());
        a.waiting.push(line(1));
        assert!(a.ready(who(1), 0).is_err(), "one waits already");
        assert!(a.ready(who(2), 0).is_ok());
        // Stored: the time runs from then on. A second word about it changes nothing.
        a.paid(who(1), true, 500);
        a.paid(who(1), false, 900);
        assert_eq!(a.waiting[0].due, Some(500 + WAIT_MS));
        a.waiting.push(line(2));
        a.paid(who(2), false, 500);
        assert_eq!(a.waiting.len(), 1, "a price that was not stored");
        a.waiting.clear();
        a.last.insert(who(1), 1_000);
        assert!(a.ready(who(1), PAUSE_MS).is_err());
        assert!(a.ready(who(1), PAUSE_MS + 1_000).is_ok());
        a.waiting.extend((10..10 + MOST as u64).map(line));
        assert!(a.ready(who(1), PAUSE_MS + 1_000).is_err(), "too many");
    }
}
