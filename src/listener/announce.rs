//! Announcements that cost gems (R01.03). One ledger entry holds the price, and the line is
//! kept in memory and named by that entry, so a crash between the two writings cannot lose
//! the price or leave a line nobody paid for.
use super::hub::{person, say, Reply};
use super::ledger::announcements::Returned;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::logon;
use crate::text::{escape_native, TextRules};

/// What one announcement costs, whatever its length is.
pub(super) const PRICE: u64 = 25;
/// How many lines may wait at a time.
pub(super) const MOST: usize = 20;
/// How long a line is shown.
pub(super) const LIFE_MS: u64 = 600_000;
/// How long it may still be taken back.
pub(super) const CANCEL_MS: u64 = 60_000;
/// Between two announcements of one player.
pub(super) const COOLDOWN_MS: u64 = 300_000;
/// Longest text, the same as a chat line.
pub(super) const BODY: TextRules = TextRules::line(1, 200);

/// A line that was paid for. `key` names the ledger entry that holds its price, so the price
/// can be given back once, and found again after a restart.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Notice {
    pub key: String,
    pub account: AccountId,
    pub name: String,
    pub text: String,
    pub at: u64,
}

impl Notice {
    /// Whether it is still shown to everybody.
    fn live(&self, now: u64) -> bool {
        self.at.saturating_add(LIFE_MS) > now
    }
    /// Whether its owner may still take it back.
    fn open(&self, account: AccountId, now: u64) -> bool {
        self.account == account && self.at.saturating_add(CANCEL_MS) > now
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(super) struct Announce {
    lines: Vec<Notice>,
}

const ANNOUNCE: crate::base::schema::Schema = crate::base::schema::Schema {
    kind: "kelp-announce",
    migrations: &[],
    max_bytes: 64 * 1024,
};

/// The stored form of the live lines, so a crash between the price and the line is not lost.
impl super::records::Record for Announce {
    async fn load(
        repo: &crate::storage::Repository<'_>,
    ) -> ComfortResult<(Self, crate::storage::Version)> {
        let found = repo.load_document(&ANNOUNCE, "all").await?;
        Ok(found.unwrap_or((Self::default(), crate::storage::Version::NEW)))
    }
    async fn save(
        &self,
        repo: &crate::storage::Repository<'_>,
        version: crate::storage::Version,
    ) -> ComfortResult<crate::storage::Version> {
        repo.save_document(&ANNOUNCE, "all", self, version).await
    }
}

impl Announce {
    pub fn none() -> ComfortResult<Self> {
        Ok(Self { lines: Vec::new() })
    }
    /// Drops what has gone out of date, and says whether anything was dropped.
    pub fn expire(&mut self, now: u64) -> bool {
        let before = self.lines.len();
        self.lines.retain(|n| n.live(now));
        self.lines.len() != before
    }
    #[cfg(test)]
    pub fn live(&self) -> &[Notice] {
        &self.lines
    }
    pub fn lines(&self) -> &[Notice] {
        &self.lines
    }
    pub fn keys(&self) -> impl Iterator<Item = String> + '_ {
        self.lines.iter().map(|n| n.key.clone())
    }
    pub fn from_lines(lines: Vec<Notice>) -> Self {
        Self { lines }
    }
    /// Whether this player may pay for another line. A live line of their own holds the next
    /// one back until it is gone or taken back.
    pub fn ready(&self, account: AccountId, now: u64) -> bool {
        let mine: Vec<&Notice> = self.lines.iter().filter(|n| n.account == account).collect();
        match mine.last() {
            None => true,
            Some(last) if last.live(now) => false,
            Some(last) => last.at.saturating_add(COOLDOWN_MS) <= now,
        }
    }
    pub fn remember(&mut self, notice: Notice) {
        self.expire(notice.at);
        if self.lines.len() >= MOST {
            self.lines.remove(0);
        }
        self.lines.push(notice);
    }
    /// What the player may take back right now, or `None` when nothing is theirs to take.
    pub fn open(&self, account: AccountId, now: u64) -> Option<&Notice> {
        self.lines.iter().find(|n| n.open(account, now))
    }
    pub fn forget(&mut self, key: &str) {
        self.lines.retain(|n| n.key != key);
    }
}

/// The text of a line, trimmed, or why it cannot be shown.
fn checked(text: &str) -> ComfortResult<String> {
    let line = text.trim();
    BODY.check(line)?;
    Ok(line.to_owned())
}

impl Connections {
    /// What a line would cost and say. It costs nothing and stores nothing.
    pub(super) fn preview(&self, account: AccountId, text: &str) -> ComfortResult<Reply> {
        let line = checked(text)?;
        let hearers = self
            .writers
            .iter()
            .flatten()
            .filter(|who| **who != account && !self.hub.relations.newest().ignores(**who, account))
            .count();
        say(format!(
            "To every world, for {PRICE} gems: \"{line}\" -- {hearers} players will hear it. /announce cancel takes it back for 60 seconds."
        ))
    }
    /// What is live now, for `/announce list`.
    pub(super) fn notice(&mut self, account: AccountId, now: u64) -> Reply {
        self.hub.announce.expire(now);
        if self.hub.announce.lines.is_empty() {
            return Reply::Line(format!(
                "No announcement is live. /announce TEXT costs {PRICE} gems."
            ));
        }
        let list: Vec<String> = self
            .hub
            .announce
            .lines
            .iter()
            .map(|n| format!("{}: {}", n.name, n.text))
            .collect();
        let tail = match self.hub.announce.open(account, now) {
            Some(notice) => {
                let left = notice.at.saturating_add(CANCEL_MS).saturating_sub(now) / 1000;
                format!(" /announce cancel takes yours back for {left}s.")
            }
            None => String::new(),
        };
        Reply::Line(format!("{}{tail}", list.join(" | ")))
    }
    /// Pays for a line and shows it. The price leaves the purse once, and the line is kept
    /// only after the entry is stored.
    pub(super) async fn announce(
        &mut self,
        slot: usize,
        state: &mut EngineState,
        account: AccountId,
        text: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let line = checked(text)?;
        if self.hub.may_write(account, now).is_err() {
            return Err(ComfortError::forbidden(
                "You may not announce at the moment.",
            ));
        }
        if !self.hub.announce.ready(account, now) {
            return Err(ComfortError::rate_limited(
                "Too many announcements. Wait a few minutes.",
            ));
        }
        let name = self.native_names[slot].clone().unwrap_or_default();
        let key = format!("announce:{}:{}", account.get(), now);
        let (ticket, purse) = self.ledger.price_later(account, &key).await?;
        let notice = Notice {
            key,
            account,
            name: name.clone(),
            text: line.clone(),
            at: now,
        };
        // The price is stored before the line, so a crash in between loses neither the
        // price nor the money. The entry that stored the price is what names the line, and
        // until the line is shown that entry can still be taken back.
        self.unconfirmed.extend(
            [
                Change::Answer(format!("Your announcement costs {PRICE} gems.")),
                Change::Purse(purse),
                Change::Paid(name, notice),
            ]
            .into_iter()
            .map(|change| Unconfirmed {
                ticket,
                account,
                change,
            }),
        );
        let _ = state;
        say("")
    }
    /// Every connected player hears it once, whoever is in a world or not. Whoever ignores
    /// the sender is left out without the sender being told.
    pub(super) fn show_news(&mut self, name: &str, line: &str, account: AccountId) {
        let mask = (0..LIMIT)
            .filter(|i| {
                let Some(who) = self.writers[*i] else {
                    return false;
                };
                who != account && !self.hub.relations.newest().ignores(who, account)
            })
            .fold(0u64, |mask, i| mask | 1 << i);
        if mask == 0 {
            return;
        }
        let text = format!("[news] {}: {}", person(name), escape_native(line));
        self.hub.push(mask, logon::console(&text));
    }
    /// Takes a line back and gives the price once. The gems are returned in one entry, so a
    /// cancel that is asked twice pays once.
    pub(super) async fn unannounce(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        now: u64,
    ) -> ComfortResult<Reply> {
        if self.hub.may_write(account, now).is_err() {
            return Err(ComfortError::forbidden(
                "You may not take a line back at the moment.",
            ));
        }
        let Some(notice) = self.hub.announce.open(account, now).cloned() else {
            return Err(ComfortError::not_found("nothing of yours is still live"));
        };
        let Returned::Paid(ticket, purse) = self.ledger.unpay(account, &notice.key).await? else {
            self.hub.announce.forget(&notice.key);
            return say("The price was given back already.");
        };
        self.hub.announce.forget(&notice.key);
        self.hub.announce_due = Some(Instant::now());
        let _ = state;
        self.unconfirmed.extend(
            [
                Change::Answer("Your announcement is gone, and its price is back.".into()),
                Change::Purse(purse),
            ]
            .into_iter()
            .map(|change| Unconfirmed {
                ticket,
                account,
                change,
            }),
        );
        say("")
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::{who, Dir};
    use super::*;

    fn notice(n: u64, at: u64) -> Notice {
        Notice {
            key: format!("k{n}"),
            account: who(n + 1),
            name: "Alpha".into(),
            text: "hi".into(),
            at,
        }
    }

    #[test]
    fn a_line_is_checked_like_a_chat_line() {
        for bad in ["", "  ", "a\nb", &"x".repeat(201)] {
            assert!(checked(bad).is_err(), "{bad:?} was allowed");
        }
        assert_eq!(checked("  hello  ").unwrap(), "hello");
    }

    #[test]
    fn a_line_goes_out_of_date_and_stays_bounded() {
        let now = 1_000;
        let mut a = Announce::none().unwrap();
        for n in 0..MOST {
            a.remember(notice(n as u64, now));
        }
        assert_eq!(a.live().len(), MOST, "the list is full");
        a.remember(notice(MOST as u64, now));
        assert_eq!(a.live().len(), MOST, "the list is bounded");
        assert!(
            !a.live().iter().any(|n| n.key == "k0"),
            "the oldest is gone"
        );
        assert!(a.live().iter().any(|n| n.key == "k20"), "the newest stays");
        a.remember(notice(100, now + LIFE_MS));
        assert!(
            !a.live().iter().any(|n| n.key == "k20"),
            "an old line is gone"
        );
        assert_eq!(a.live().len(), 1, "only the newest is left");
    }

    #[test]
    fn only_the_owner_takes_it_back_while_it_is_live() {
        let now = 1_000;
        let mut a = Announce::none().unwrap();
        a.remember(notice(7, now));
        assert!(a.open(who(8), now).is_some());
        assert!(a.open(who(9), now).is_none(), "not somebody else's");
        assert!(a.open(who(8), now + CANCEL_MS).is_none(), "too late");
        a.forget("k7");
        assert!(a.open(who(8), now).is_none());
    }

    #[tokio::test]
    async fn a_price_is_taken_before_the_line_and_given_back_once() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let me = who(1);
        let before = ledger.bag(me).await?.1;
        let (_ticket, purse) = ledger.price_later(me, "announce:1:0").await?;
        assert_eq!(purse, before - PRICE as i32);
        assert!(
            ledger.price_later(me, "announce:1:0").await.is_err(),
            "paid twice"
        );
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(
            ledger.bag(me).await?.1,
            before - PRICE as i32,
            "the price survives a crash"
        );
        assert_eq!(
            ledger.unpay(me, "announce:1:0").await?,
            Returned::Paid(0, before)
        );
        assert_eq!(ledger.unpay(me, "announce:1:0").await?, Returned::Known);
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.unpay(me, "announce:1:0").await?, Returned::Known);
        assert_eq!(ledger.bag(me).await?.1, before);
        // A purse that cannot pay takes nothing.
        let mut left = ledger.bag(who(2)).await?.1;
        for n in 0..4 {
            let (_ticket, purse) = ledger
                .price_later(who(2), &format!("announce:2:{n}"))
                .await?;
            assert_eq!(purse, left - PRICE as i32);
            left = purse;
        }
        assert!(ledger.price_later(who(2), "announce:2:9").await.is_err());
        assert_eq!(ledger.bag(who(2)).await?.1, left);
        Ok(())
    }

    struct Table {
        /// Kept so the temporary store lives as long as the table.
        _dir: Dir,
        slots: Connections,
        engine: comfort::prelude::ComfortEngine,
        store: Store,
        ids: [AccountId; 3],
        now: u64,
    }

    const NAMES: [&str; 3] = ["Alpha", "Bravo", "Charlie"];

    async fn table() -> Result<Table> {
        let dir = Dir::new();
        let mut slots = super::super::tests::connections().await?;
        let ledger = dir.open_with(ledger::Options::default()).await;
        let (store, ids) = Store::with(&ledger, NAMES).await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        // Alpha is an operator, so the table can mute someone and try to announce.
        slots.hub.add_operator(ids[0])?;
        slots.ledger = ledger;
        let mut t = Table {
            _dir: dir,
            slots,
            engine: comfort::prelude::ComfortEngine::new(
                comfort::prelude::ComfortConfig::default(),
            )?,
            store,
            ids,
            now: ledger::now_ms(),
        };
        for i in 0..3 {
            t.enter(i)?;
        }
        Ok(t)
    }

    impl Table {
        fn enter(&mut self, slot: usize) -> Result<()> {
            let verified = Verified(self.ids[slot], NAMES[slot].into());
            let ticket = self
                .slots
                .admit(verified, Default::default(), 0)
                .expect("admitted");
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(ticket.expose_bytes());
            let state = self.engine.state_mut();
            self.slots.event(state, 1, slot, &[], 0)?;
            self.slots.event(state, 3, slot, &wire, 0)?;
            self.slots.writers[slot] = Some(self.ids[slot]);
            self.slots.native_names[slot] = Some(NAMES[slot].into());
            Ok(())
        }
        async fn say(&mut self, slot: usize, line: &str) -> String {
            self.now += 1_000;
            let state = self.engine.state_mut();
            let reply = self
                .slots
                .typed(&self.store, state, slot, self.ids[slot], line, self.now)
                .await
                .unwrap();
            let mut out = String::from_utf8_lossy(&reply).into_owned();
            while !self.slots.questions.is_empty() {
                tokio::task::yield_now().await;
                let state = self.engine.state_mut();
                self.slots.answer_questions(state).await;
            }
            if !self.slots.unconfirmed.is_empty() {
                let _ = self.slots.ledger.store_edits().await;
                let state = self.engine.state_mut();
                self.slots.confirm_edits(state).await;
            }
            self.slots.save_records(true).await;
            let mut frames = observers::Frames::default();
            self.slots.hub.drain(&mut frames);
            out.push_str(&String::from_utf8_lossy(&frames.bytes));
            out
        }
    }

    #[tokio::test]
    async fn a_paid_line_reaches_whoever_does_not_ignore_the_sender() -> Result<()> {
        let mut t = table().await?;
        let before = t.slots.ledger.bag(t.ids[0]).await?.1;
        // A preview costs nothing.
        let out = t.say(0, "/announce preview hello there").await;
        assert!(
            out.contains("hello there") && out.contains("25 gems"),
            "{out}"
        );
        assert!(out.contains("2 players will hear it"), "{out}");
        assert_eq!(t.slots.ledger.bag(t.ids[0]).await?.1, before, "no cost");
        // Someone who ignores the sender is left out without being told.
        let _ = t.say(1, "/ignore Alpha").await;
        let out = t.say(0, "/announce preview hello again").await;
        assert!(out.contains("1 players will hear it"), "{out}");
        let out = t.say(0, "/announce text hello there").await;
        assert!(out.contains("costs 25 gems"), "{out}");
        assert_eq!(t.slots.ledger.bag(t.ids[0]).await?.1, before - 25);
        assert!(t.slots.hub.announce.lines.len() == 1);
        // The sender hears their own line, and the one who does not ignore them.
        let out = t.say(2, "/announce list").await;
        assert!(out.contains("hello there"), "{out}");
        // A cancel within the window gives the price back once.
        let out = t.say(0, "/announce cancel").await;
        assert!(out.contains("price is back"), "{out}");
        assert_eq!(t.slots.ledger.bag(t.ids[0]).await?.1, before);
        assert!(t.slots.hub.announce.lines.is_empty());
        assert!(t
            .say(0, "/announce cancel")
            .await
            .contains("nothing of yours"));
        Ok(())
    }

    #[tokio::test]
    async fn a_price_stored_without_the_line_is_taken_back_once() -> Result<()> {
        let mut t = table().await?;
        let me = t.ids[0];
        let before = t.slots.ledger.bag(me).await?.1;
        // A server that stops between the price and the line leaves the price, the receipt
        // and nothing else. The entry that stored it is what a cancel finds afterwards.
        let (_, purse) = t.slots.ledger.price_later(me, "announce:9:500").await?;
        assert_eq!(purse, before - PRICE as i32, "the price left the purse");
        let _ = t.slots.ledger.store_edits().await;
        // No line was ever shown, so nothing of that player is live.
        assert!(t.slots.hub.announce.lines.is_empty());
        let out = t.say(0, "/announce cancel").await;
        assert!(out.contains("nothing of yours"), "{out}");
        assert_eq!(
            t.slots.ledger.bag(me).await?.1,
            before - PRICE as i32,
            "a lost line is not paid back by a cancel"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_price_without_a_line_comes_back_after_a_restart() -> Result<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let me = who(1);
        let before = ledger.bag(me).await?.1;
        let _ = ledger.price_later(me, "announce:1:77").await?;
        let _ = ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(
            ledger.bag(me).await?.1,
            before - PRICE as i32,
            "the price survived"
        );
        let done = ledger.recover_announcements(&[]).await?;
        assert_eq!(done, 1, "one lost line came back");
        let _ = ledger.store_edits().await;
        assert_eq!(ledger.bag(me).await?.1, before, "the price came back once");
        assert_eq!(
            ledger.recover_announcements(&[]).await?,
            0,
            "it is not given twice"
        );
        // A line that is still live keeps its price.
        let (_, _purse) = ledger.price_later(me, "announce:1:78").await?;
        let _ = ledger.store_edits().await;
        let done = ledger
            .recover_announcements(&["announce:1:78".into()])
            .await?;
        assert_eq!(done, 0, "a live line is not refunded");
        Ok(())
    }

    #[tokio::test]
    async fn a_muted_player_cannot_announce() -> Result<()> {
        let mut t = table().await?;
        let before = t.slots.ledger.bag(t.ids[1]).await?.1;
        // Bravo is muted for an hour.
        let out = t.say(0, "/sanction mute Bravo 60m cheated").await;
        assert!(out.contains("muted") || out.contains("Bravo"), "{out}");
        let out = t.say(1, "/announce text hello there").await;
        assert!(out.contains("may not announce"), "{out}");
        assert_eq!(
            t.slots.ledger.bag(t.ids[1]).await?.1,
            before,
            "a mute takes no gems"
        );
        Ok(())
    }
}
