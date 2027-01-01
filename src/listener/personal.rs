//! Checkpoints, dialog styles and personas. Each is a small record of one account, written
//! beside the simulation. It counts, and the player is told, once it is stored.
use super::*;
use crate::logon::console;

pub(super) enum Personal {
    Point(Checkpoint),
    Style(Box<dialogs::Unsaved>),
    Persona(Box<persona::Turned>),
}
impl Personal {
    fn is_point(&self) -> bool {
        matches!(self, Self::Point(_))
    }
    fn is_like(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

pub(super) struct Saving {
    account: AccountId,
    what: Personal,
    task: tokio::task::JoinHandle<bool>,
}

impl Connections {
    /// Experience for a player. Everyone in the world hears of a new level.
    pub(super) fn learn(&mut self, state: &EngineState, account: AccountId, experience: u64) {
        let experience = self.with_events(experience, ledger::now_ms());
        let level = self.hub.standings.gain(account, experience);
        self.keep_standings();
        let there = self
            .slot_of(account)
            .and_then(|i| Some((i, self.here(state, i)?)));
        let (Some(level), Some((slot, (player, world)))) = (level, there) else {
            return;
        };
        let text = format!("{} is now level {level}!", self.name_of(slot));
        let bubble = crate::logon::bubble(player.get() as i32, &text);
        self.show(state, &world, &crate::logon::console(&text));
        self.show(state, &world, &bubble);
        if let Some(p) = state.players.get(&player) {
            let (x, y) = (p.body.x + p.body.width / 2., p.body.y + p.body.height / 2.);
            self.show(state, &world, &crate::logon::particle(46, x, y));
        }
    }
    /// Counts the time of a visit that ends now.
    pub(super) fn clock_out(&mut self, slot: usize) {
        let since = self.since[slot].take();
        if let Some((since, account)) = since.zip(self.writers[slot]) {
            self.hub
                .standings
                .played(account, since.elapsed().as_secs());
            self.keep_standings();
        }
    }
    pub(super) fn keep_standings(&mut self) {
        let due = Instant::now() + Duration::from_secs(30);
        self.hub.progress_due.get_or_insert(due);
    }

    pub(super) fn saves_point(&self, account: AccountId) -> bool {
        self.saving
            .iter()
            .any(|s| s.account == account && s.what.is_point())
    }

    /// Begins to store a record. An account has at most one of each kind on the way,
    /// so an older write cannot overtake a newer one.
    pub(super) fn save_personal(&mut self, store: &Store, account: AccountId, what: Personal) {
        let same = |s: &Saving| s.account == account && s.what.is_like(&what);
        if self.saving.iter().any(same) {
            return self.saved_personal(None, account, what, 0);
        }
        let task = match &what {
            Personal::Point(point) => store.save_checkpoint(account, point),
            Personal::Style(unsaved) => store.save_style(account, unsaved.style.0.join("|")),
            Personal::Persona(turned) => store.save_persona(account, turned.persona.clone()),
        };
        self.saving.push(Saving {
            account,
            what,
            task,
        });
    }

    /// Notes what is stored by now. On shutdown it waits for all of it.
    pub(super) async fn confirm_personal(&mut self, state: &EngineState, now: u64, wait: bool) {
        for mut saving in std::mem::take(&mut self.saving) {
            if !wait && !saving.task.is_finished() {
                self.saving.push(saving);
                continue;
            }
            let stored = (&mut saving.task).await.unwrap_or(false);
            self.saved_personal(stored.then_some(state), saving.account, saving.what, now);
        }
    }

    /// `state` is there if the record was stored.
    fn saved_personal(
        &mut self,
        state: Option<&EngineState>,
        account: AccountId,
        what: Personal,
        now: u64,
    ) {
        let stored = state.is_some();
        // The next login reads the store, but a ticket may already be waiting.
        if stored {
            for known in self.names.iter_mut().filter(|k| k.id == account) {
                match &what {
                    Personal::Point(point) => known.point = Some(point.clone()),
                    Personal::Style(unsaved) => known.style = unsaved.style.clone(),
                    Personal::Persona(turned) => known.persona = turned.persona.clone(),
                }
            }
        }
        // Players without a world have a slot as well, but none of an earlier
        // connection counts, because slots are cleared when it ends.
        let Some(i) = self.accounts.iter().position(|a| *a == Some(account)) else {
            return;
        };
        let reply: Arc<[u8]> = match what {
            Personal::Point(point) if stored => {
                self.points[i] = Some(point);
                console("Checkpoint saved.").into()
            }
            Personal::Point(_) => console("Could not save checkpoint.").into(),
            Personal::Style(unsaved) => {
                if stored {
                    self.styles[i] = unsaved.style.clone();
                }
                self.dialogs[i].saved(*unsaved, stored, now)
            }
            Personal::Persona(turned) => match state {
                Some(state) => return self.turned(state, i, *turned),
                None => console("That could not be saved. Try again.").into(),
            },
        };
        if self.writers[i] == Some(account) {
            self.hub.answer(i, reply);
        }
    }
}
