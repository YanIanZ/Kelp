//! Commands that name other accounts. Names are looked up beside the simulation, and
//! the command is handled again once they are known.
//!
//! A command that needs a name must ask for it before it changes anything, because
//! the first attempt is given up when one is missing.
use super::*;
use crate::social::Mailbox;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::OwnedSemaphorePermit;

/// Longer than a healthy store needs, shorter than players wait.
const PATIENCE: Duration = Duration::from_secs(5);
/// Lookups at the same time, including those nobody waits for any more.
pub(super) const LOOKUPS: usize = 16;

/// What is known about accounts, and what somebody wanted to know.
#[derive(Default)]
pub(super) struct Names {
    /// As typed. Nothing if there is no such account.
    typed: BTreeMap<String, Option<(AccountId, String)>>,
    shown: BTreeMap<AccountId, String>,
    /// With the names of everyone who wrote.
    mail: BTreeMap<AccountId, Mailbox>,
    missing: RefCell<Missing>,
}
#[derive(Clone, Default, PartialEq)]
pub(super) struct Missing {
    typed: BTreeSet<String>,
    shown: BTreeSet<AccountId>,
    mail: BTreeSet<AccountId>,
}

impl Names {
    /// Account with a name, whether online or not.
    pub fn account(&self, typed: &str) -> ComfortResult<(AccountId, String)> {
        let found = self.typed.get(typed);
        if found.is_none() {
            self.missing.borrow_mut().typed.insert(typed.into());
        }
        found
            .cloned()
            .flatten()
            .ok_or_else(|| ComfortError::not_found("no player with this name"))
    }
    pub fn show(&self, id: AccountId) -> String {
        self.shown.get(&id).cloned().unwrap_or_else(|| {
            self.missing.borrow_mut().shown.insert(id);
            "unknown".into()
        })
    }
    /// The letters of an account as of now.
    pub fn mailbox(&self, of: AccountId) -> Option<&Mailbox> {
        let found = self.mail.get(&of);
        if found.is_none() {
            self.missing.borrow_mut().mail.insert(of);
        }
        found
    }
    pub fn missing(&self) -> Option<Missing> {
        let missing = self.missing.borrow().clone();
        (missing != Missing::default()).then_some(missing)
    }

    /// Reads accounts. A name that cannot exist is treated like an unknown one. An
    /// error of the store is an error, so nobody hears that a player does not exist
    /// only because the store is down.
    pub async fn read(store: &Store, wanted: Missing) -> Result<Self> {
        let mut names = Self::default();
        for typed in wanted.typed {
            let found = match accounts::key(&typed) {
                Ok(_) => store.find(&typed).await?,
                Err(_) => None,
            };
            let found = found.map(|(id, name)| (id, crate::text::escape_native(&name)));
            names.typed.insert(typed, found);
        }
        let mut unknown = wanted.shown;
        for id in wanted.mail {
            let mailbox = store.mailbox(id).await?;
            unknown.extend(mailbox.letters().iter().filter_map(|l| l.from));
            names.mail.insert(id, mailbox);
        }
        for id in unknown {
            // An account that is gone is shown as unknown.
            if let Ok(name) = store.name(id).await {
                let name = crate::text::escape_native(&name);
                names.shown.insert(id, name);
            }
        }
        Ok(names)
    }
}

/// At most one per connection.
pub(super) struct Question {
    slot: usize,
    /// All of these must still be true when the answer arrives.
    peer: Peer,
    account: AccountId,
    player: PlayerId,
    world: WorldId,
    pub(super) ask: hub::Ask,
    task: tokio::task::JoinHandle<Option<Names>>,
    since: Instant,
}
impl Question {
    pub(super) fn slot(&self) -> usize {
        self.slot
    }
}

fn look_up(
    store: &Store,
    wanted: Missing,
    permit: OwnedSemaphorePermit,
) -> tokio::task::JoinHandle<Option<Names>> {
    let (store, runtime) = (store.clone(), tokio::runtime::Handle::current());
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        runtime.block_on(async {
            let read = Names::read(&store, wanted);
            timeout(PATIENCE, read).await.ok()?.ok()
        })
    })
}

impl Connections {
    /// Looks names up for a command of a player in a world.
    pub(super) fn ask_later(
        &mut self,
        store: &Store,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        ask: hub::Ask,
        wanted: Missing,
    ) -> ComfortResult<()> {
        if self.questions.iter().any(|q| q.slot == slot) {
            return Err(ComfortError::rate_limited(
                "Wait for the answer to your last command.",
            ));
        }
        let gone = || ComfortError::not_found("player");
        let peer = self.peers[slot].ok_or_else(gone)?;
        let (player, world) = self.here(state, slot).ok_or_else(gone)?;
        let permit = self
            .lookups
            .clone()
            .try_acquire_owned()
            .map_err(|_| ComfortError::rate_limited("Too busy. Try again."))?;
        self.questions.push(Question {
            slot,
            peer,
            account,
            player,
            world,
            ask,
            task: look_up(store, wanted, permit),
            since: Instant::now(),
        });
        Ok(())
    }

    /// Handles commands whose names are known by now. Never waits for the store.
    pub(super) async fn answer_questions(&mut self, state: &mut EngineState) {
        let mut n = 0;
        while n < self.questions.len() {
            let q = &self.questions[n];
            let (done, late) = (q.task.is_finished(), q.since.elapsed() >= PATIENCE);
            if !done && !late {
                n += 1;
                continue;
            }
            let q = self.questions.remove(n);
            // Who has left, or is somewhere else now, gets no answer and changes nothing.
            if self.peers[q.slot] != Some(q.peer)
                || self.writers[q.slot] != Some(q.account)
                || self.here(state, q.slot) != Some((q.player, q.world))
                || self
                    .gate
                    .authorize(q.peer, Permission::GameplayConnect)
                    .is_err()
            {
                continue;
            }
            let names = match done {
                true => q.task.await.ok().flatten(),
                false => None,
            };
            let reply = match names {
                Some(names) => {
                    let now = ledger::now_ms();
                    let result = self
                        .perform(&names, state, q.slot, q.account, q.ask, now)
                        .await;
                    self.reply(q.slot, result)
                }
                None => crate::logon::console("Names cannot be looked up now. Try later.").into(),
            };
            if !reply.is_empty() {
                self.hub.answer(q.slot, reply);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::connections;
    use super::*;

    struct Table {
        slots: Connections,
        engine: ComfortEngine,
        store: Store,
        /// Of the player in slot 0, and of somebody else.
        ids: [AccountId; 2],
        /// Commands are limited per second.
        now: u64,
    }
    async fn table() -> Result<Table> {
        let mut slots = connections().await?;
        let (store, ids) = Store::with(&slots.ledger, ["Player", "Other"]).await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        let mut table = Table {
            slots,
            engine: ComfortEngine::new(ComfortConfig::default())?,
            store,
            ids,
            now: 0,
        };
        table.enter()?;
        Ok(table)
    }
    impl Table {
        fn enter(&mut self) -> Result<()> {
            let verified = Verified(self.ids[0], "Player".into());
            let ticket = self.slots.admit(verified, Default::default(), 0).unwrap();
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(ticket.expose_bytes());
            let state = self.engine.state_mut();
            self.slots.event(state, 1, 0, &[], 0)?;
            self.slots.event(state, 3, 0, &wire, 0)?;
            self.slots.writers[0] = Some(self.ids[0]);
            Ok(())
        }
        async fn say(&mut self, line: &str) -> String {
            self.now += 60_000;
            let state = self.engine.state_mut();
            let slots = &mut self.slots;
            let reply = slots
                .typed(&self.store, state, 0, self.ids[0], line, self.now)
                .await;
            String::from_utf8_lossy(&reply.unwrap()).into_owned()
        }
        async fn settle(&mut self) {
            while !self.slots.questions.is_empty() {
                tokio::task::yield_now().await;
                let state = self.engine.state_mut();
                self.slots.answer_questions(state).await;
            }
            self.slots.save_records(true).await;
        }
        async fn asked(&self) -> bool {
            let relations = self.slots.ledger.relations().await.unwrap().0;
            let mut from = relations.requests_to(self.ids[1]);
            from.any(|id| id == self.ids[0])
        }
        fn heard(&mut self) -> String {
            let mut frames = observers::Frames::default();
            self.slots.hub.drain(&mut frames);
            String::from_utf8_lossy(&frames.bytes).into_owned()
        }
    }

    #[tokio::test]
    async fn commands_with_names_are_answered_later_and_once() -> Result<()> {
        let mut t = table().await?;
        // Capitals do not matter, and nothing happens before the name is known.
        assert!(t.say("/friend oTHER").await.is_empty());
        assert_eq!(t.slots.questions.len(), 1);
        assert!(t.say("/friend Other").await.contains("Wait for the answer"));
        t.settle().await;
        assert!(t.asked().await);
        let heard = t.heard();
        assert_eq!(heard.matches("Other was asked").count(), 1, "{heard:?}");
        // Names in answers, unknown names, and names that cannot exist.
        assert!(t
            .say("/friends")
            .await
            .contains("currently have no friends"));
        // The other one accepts, so that there is a name to show.
        let mut next = t.slots.hub.relations.newest().clone();
        assert!(next.request(t.ids[1], t.ids[0])?);
        // The list has only friends who are here, and everyone who asks.
        assert!(next.unfriend(t.ids[0], t.ids[1]) && !next.request(t.ids[1], t.ids[0])?);
        let then = records::Follow::default();
        t.slots.hub.relations.change(next, then)?;
        t.slots.save_records(true).await;
        assert!(t.say("/friends").await.is_empty());
        t.settle().await;
        assert!(t.heard().contains("Other"));
        for name in ["Nobody", "x"] {
            let direct = t.say(&format!("/friend {name}")).await;
            t.settle().await;
            let told = direct + &t.heard();
            assert!(
                told.contains("no player with this name"),
                "{name}: {told:?}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn late_answers_never_reach_or_act_for_anyone_else() -> Result<()> {
        // Leaves, is replaced by a new connection, changes worlds, or is logged out.
        for case in 0..4 {
            let mut t = table().await?;
            t.say("/friend Other").await;
            let state = t.engine.state_mut();
            match case {
                0 => t.slots.forget(state, 0),
                1 => {
                    // As if the end of the connection had not been noticed.
                    let q = t.slots.questions.pop().unwrap();
                    t.slots.forget(state, 0);
                    t.enter()?;
                    t.slots.questions.push(q);
                }
                2 => {
                    let player = t.slots.here(state, 0).unwrap().0;
                    let world = WorldId::parse("REEF")?;
                    state.players.get_mut(&player).unwrap().world_id = world;
                }
                _ => t.slots.gate.revoke_account(t.ids[0]),
            }
            t.settle().await;
            assert!(!t.asked().await, "case {case}");
            assert!(t.heard().is_empty(), "case {case}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_silent_store_ends_the_question_and_lookups_are_bounded() -> Result<()> {
        let mut t = table().await?;
        t.say("/friend Other").await;
        // The store never answers.
        let q = &mut t.slots.questions[0];
        q.task = tokio::spawn(std::future::pending());
        let state = t.engine.state_mut();
        t.slots.answer_questions(state).await;
        assert_eq!(t.slots.questions.len(), 1, "still waiting");
        t.slots.questions[0].since = Instant::now() - PATIENCE;
        t.settle().await;
        assert!(t.heard().contains("cannot be looked up now"));
        assert!(!t.asked().await);
        // Lookups nobody waits for any more still count.
        let lookups = t.slots.lookups.clone();
        let _all = lookups.acquire_many_owned(LOOKUPS as u32).await?;
        assert!(t.say("/friend Other").await.contains("Too busy"));
        assert!(t.slots.questions.is_empty());
        Ok(())
    }

    #[tokio::test]
    #[ignore = "measurement"]
    async fn lookup_cost() -> Result<()> {
        let mut t = table().await?;
        let (mut inside, mut beside) = (Vec::new(), Vec::new());
        for _ in 0..200 {
            let wanted = Missing {
                mail: BTreeSet::new(),
                typed: ["Other".to_owned()].into(),
                shown: t.ids.into(),
            };
            let begin = Instant::now();
            Names::read(&t.store, wanted).await?;
            inside.push(begin.elapsed());
            let begin = Instant::now();
            t.say("/friend Other").await;
            beside.push(begin.elapsed());
            t.settle().await;
        }
        for (name, mut times) in [("three names, waiting", inside), ("command now", beside)] {
            times.sort_unstable();
            println!(
                "{name}: p50 {:?}, p99 {:?}, max {:?}",
                times[99], times[197], times[199]
            );
        }
        Ok(())
    }
}
