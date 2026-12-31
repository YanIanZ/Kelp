//! Letters between players, also to those who are away, with goods for friends. Each account
//! has a record of its own, which is only read and written beside the simulation.
use super::hub::{say, Reply};
use super::menus::{Place, Sheet};
use super::questions::Names;
use super::records::Follow;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::ContainerId;
use crate::dialogs::Tone;
use crate::social::{Letter, Mailbox, Parcel};
use crate::text::{format, RichText, TextColor};

/// Between two letters of a player.
const PAUSE_MS: u64 = 5_000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Errand {
    Write(String, String),
    /// A friend, an item, how many, gems to send along, and words.
    Send(String, u32, u32, u64, String),
    Delete(u64),
    /// A container and its revision, and the letter that told of it.
    Take(u64, u64, u64),
}

/// A letter whose goods are not stored yet.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Post {
    to: AccountId,
    /// Of the sender and of whoever gets it.
    names: (String, String),
    body: String,
    parcel: Option<Parcel>,
    /// Gems that travel in their own entry and are stored before the letter.
    gems: u64,
}

/// A change of a mailbox on its way to the store.
pub(super) struct Mailing {
    task: tokio::task::JoinHandle<ComfortResult<()>>,
    then: Follow,
    /// What to say if it fails for a reason that is not the player's.
    lost: &'static str,
}

fn goods(p: &Parcel) -> String {
    let raw = u32::try_from(p.item.get()).unwrap_or(0);
    let name = blocks::name(raw).unwrap_or("item".into());
    let gems = if p.gems > 0 {
        format!(" and {} gems", p.gems)
    } else {
        String::new()
    };
    format!("{} {name}{gems}", p.count)
}
fn sender(names: &Names, letter: &Letter) -> String {
    letter.from.map_or("Kelp".into(), |id| names.show(id))
}
/// Goods of a letter, if they still wait.
fn waits<'a>(letter: &Letter, waiting: &'a [Parcel]) -> Option<&'a Parcel> {
    let parcel = letter.parcel?;
    let same = |p: &&Parcel| (p.container, p.revision) == (parcel.container, parcel.revision);
    waiting.iter().find(same)
}

fn list(
    names: &Names,
    mailbox: &Mailbox,
    waiting: &[Parcel],
    (page, sends): (usize, bool),
) -> ComfortResult<Sheet> {
    let letters: Vec<_> = mailbox.letters().iter().rev().collect();
    let told = |p: &&Parcel| letters.iter().any(|l| waits(l, waiting) == Some(*p));
    // The server may have stopped between the goods and their letter.
    let lone: Vec<_> = waiting.iter().filter(|p| !told(p)).collect();
    let s = Sheet::new("mail", "Mail", cards::WRENCH)?
        .when(letters.is_empty() && lone.is_empty(), |s| {
            s.text("Nobody has written to you yet.")
        })
        .text("Letters stay for 30 days, and longer if goods wait in them.")
        .space();
    let s = lone.into_iter().enumerate().fold(s, |s, (n, p)| {
        let line = format!("/mail take {} {} 0", p.container.get(), p.revision);
        let label = format!("Take {}, which came without a letter", goods(p));
        s.types(&format!("lone.{n}"), &label, Tone::Primary, line)
    });
    let s = s.rows(&letters, page, Place::Mail, |l| {
        let new = if l.read { "" } else { "NEW: " };
        let with = match (waits(l, waiting), l.gems) {
            (Some(p), 0) => format!(", with {}", goods(p)),
            (Some(p), gems) => format!(", with {} and {gems} gems", goods(p)),
            (None, 0) => String::new(),
            (None, gems) => format!(", with {gems} gems"),
        };
        let label = format!("{new}{}{}", sender(names, l), with);
        (label, Some(menus::Step::Go(Place::Letter(l.id))))
    });
    Ok(s.space()
        .write("player", "Write to", 1, 24)
        .submit(
            "write",
            "Write a letter",
            Tone::Primary,
            "/mail to {player}",
        )
        .when(sends, |s| {
            s.submit(
                "pack",
                "Send goods to a friend",
                Tone::Plain,
                "/mail pack {player}",
            )
        })
        .back(Place::Home))
}

fn letter(names: &Names, l: &Letter, waiting: &[Parcel], now: u64) -> ComfortResult<Sheet> {
    let from = sender(names, l);
    let age = format::duration(now.saturating_sub(l.sent_at).max(60_000));
    let s = Sheet::new("letter", &format!("Letter from {from}"), cards::WRENCH)?
        .text(RichText::default().colored(format!("{age} ago"), TextColor::Gray))
        .space()
        .when(!l.body.is_empty(), |s| s.text(RichText::new(&l.body)))
        .space();
    let s = match (l.parcel, waits(l, waiting)) {
        (Some(_), Some(p)) => {
            let line = format!("/mail take {} {} {}", p.container.get(), p.revision, l.id);
            s.types("take", &format!("Take {}", goods(p)), Tone::Primary, line)
        }
        (Some(p), None) => s.text(format!("You have taken {}.", goods(&p))),
        _ => s,
    };
    Ok(s.when(l.from.is_some(), |s| {
        s.types("answer", "Answer", Tone::Plain, format!("/mail to {from}"))
    })
    .when(waits(l, waiting).is_none(), |s| {
        s.types(
            "delete",
            "Delete",
            Tone::Danger,
            format!("/mail delete {}", l.id),
        )
    })
    .back(Place::Mail(0)))
}

fn writing(name: &str) -> ComfortResult<Sheet> {
    Ok(
        Sheet::new("write", &format!("Letter to {name}"), cards::WRENCH)?
            .text("They can read it when they come back. Up to 200 characters.")
            .write("text", "Letter", 1, 200)
            .submit(
                "send",
                "Send",
                Tone::Primary,
                format!("/mail write {name} {{text}}"),
            )
            .back(Place::Mail(0)),
    )
}

fn picking(name: &str, bag: &[(u32, u32)], page: usize) -> ComfortResult<Sheet> {
    let s = Sheet::new("pack", &format!("Goods for {name}"), cards::WRENCH)?
        .text("What do you want to send?")
        .go("gems", "Send only gems", Place::Gemming(name.into()))
        .when(bag.is_empty(), |s| s.text("Your backpack is empty."));
    // The list turns its pages by a plain number, so the name travels with the rows only.
    let s = bag
        .iter()
        .skip(page * 8)
        .take(8)
        .fold(s, |s, (raw, count)| {
            let label = blocks::name(*raw).unwrap_or("item".into());
            let to = Place::Packing(name.into(), *raw);
            s.go(
                &format!("item.{raw}"),
                &format!("{label}, you have {count}"),
                to,
            )
        });
    Ok(s.when(bag.len() > (page + 1) * 8, |s| {
        s.go("next", "Next page", Place::Picking(name.into(), page + 1))
    })
    .when(page > 0, |s| {
        s.go(
            "previous",
            "Previous page",
            Place::Picking(name.into(), page - 1),
        )
    })
    .back(Place::Mail(0)))
}

fn gemming(name: &str) -> ComfortResult<Sheet> {
    Ok(
        Sheet::new("gemming", &format!("Gems for {name}"), cards::WRENCH)?
            .text("Gems leave your purse for good. You cannot take them back.")
            .write("gems", "How many gems", 1, 7)
            .write("text", "Letter", 1, 200)
            .submit(
                "send",
                "Send for good",
                Tone::Danger,
                format!("/mail gems {name} {{gems}} {{text}}"),
            )
            .back(Place::Picking(name.into(), 0)),
    )
}

fn packing(name: &str, (raw, held): (u32, u32), purse: i32) -> ComfortResult<Sheet> {
    let what = blocks::name(raw).unwrap_or("item".into());
    let s = Sheet::new("packing", &format!("{what} for {name}"), raw)?;
    if held == 0 {
        let s = s.text("You have none of it any more.");
        return Ok(s.back(Place::Picking(name.into(), 0)));
    }
    let most = i64::from(held.min(ledger::CAPACITY));
    // What they may send of the purse, so an old page cannot spend what is gone.
    let gems = i64::from(purse.max(0));
    Ok(s.text(format!(
        "You have {held}. You cannot take back what you send."
    ))
    .with(|d| d.number("count", "How many", 1, 1, most))
    .when(gems > 0, |d| d.count("gems", "Gems to send too", 0, gems))
    .write("text", "Letter", 1, 200)
    .submit(
        "send",
        "Send for good",
        Tone::Danger,
        format!("/mail send {name} {raw} {{count}} {{gems}} {{text}}"),
    )
    .back(Place::Picking(name.into(), 0)))
}

impl Connections {
    /// One of the pages of this module, or nothing if it is another page.
    pub(super) async fn mail_page(
        &mut self,
        names: &Names,
        bag: Vec<(u32, u32)>,
        account: AccountId,
        place: &Place,
        now: u64,
    ) -> Option<ComfortResult<Sheet>> {
        let off = || Some(Err(ComfortError::not_found("this is switched off")));
        let sends = self.hub.features.market;
        match place {
            Place::Mail(_) | Place::Letter(_) | Place::WritingTo(_)
                if !self.hub.features.social =>
            {
                off()
            }
            Place::Picking(..) | Place::Packing(..) | Place::Gemming(_)
                if !(self.hub.features.social && sends) =>
            {
                off()
            }
            Place::Mail(page) => {
                let mailbox = names.mailbox(account).cloned().unwrap_or_default();
                let waiting = self.ledger.parcels(account).await;
                Some(list(names, &mailbox, &waiting, (*page, sends)))
            }
            Place::Letter(id) => {
                // The first attempt only finds out that the letters have to be read.
                let Some(mailbox) = names.mailbox(account) else {
                    return Some(list(names, &Mailbox::default(), &[], (0, sends)));
                };
                let found = match mailbox.get(*id) {
                    Ok(found) => found,
                    Err(e) => return Some(Err(e)),
                };
                let waiting = self.ledger.parcels(account).await;
                let sheet = letter(names, found, &waiting, now);
                if !found.read {
                    let id = *id;
                    self.mail(account, Follow::default(), "", move |m| {
                        m.read(id).map(drop)
                    });
                }
                Some(sheet)
            }
            Place::WritingTo(name) => {
                Some(names.account(name).and_then(|(_, name)| writing(&name)))
            }
            Place::Picking(name, page) => Some(
                names
                    .account(name)
                    .and_then(|(_, name)| picking(&name, &bag, *page)),
            ),
            Place::Packing(name, raw) => {
                let held = bag.iter().find(|(id, _)| id == raw).map_or(0, |b| b.1);
                let purse = self.ledger.bag(account).await.map_or(0, |b| b.1);
                Some(packing(name, (*raw, held), purse))
            }
            Place::Gemming(name) => Some(names.account(name).and_then(|(_, name)| gemming(&name))),
            _ => None,
        }
    }

    /// Begins to change a mailbox. `then` happens once it is stored.
    fn mail(
        &mut self,
        of: AccountId,
        then: Follow,
        lost: &'static str,
        change: impl Fn(&mut Mailbox) -> ComfortResult<()> + Send + Sync + 'static,
    ) {
        let task = Store(self.ledger.records()).change_mailbox(of, change);
        self.hub.mailings.push(Mailing { task, then, lost });
    }

    /// Whether anybody still waits for a letter to be stored.
    pub(super) async fn mail_step(&mut self, wait: bool) {
        for mut mailing in std::mem::take(&mut self.hub.mailings) {
            if !wait && !mailing.task.is_finished() {
                self.hub.mailings.push(mailing);
                continue;
            }
            let failed = |_| Err(ComfortError::storage("mail task ended early"));
            match (&mut mailing.task).await.unwrap_or_else(failed) {
                Ok(()) => self.follow(mailing.then, true),
                Err(e) => {
                    let internal = matches!(e.kind(), ErrorKind::Storage | ErrorKind::Internal);
                    let text = match mailing.lost {
                        "" if internal => "That could not be saved. Try later.",
                        "" => e.message(),
                        lost => lost,
                    };
                    match mailing.then.account {
                        Some(account) => self.tell(account, text),
                        None if internal => eprintln!("qa mail note failed"),
                        None => {}
                    }
                }
            }
        }
    }

    /// Letters of one player follow each other slowly.
    fn may_mail(&mut self, account: AccountId, now: u64) -> ComfortResult<()> {
        self.hub.may_write(account, now)?;
        self.hub.mailed.retain(|_, at| now < *at + PAUSE_MS);
        if self.hub.mailed.contains_key(&account) {
            return Err(ComfortError::rate_limited(
                "Wait a few seconds before you write again.",
            ));
        }
        self.hub.mailed.insert(account, now);
        Ok(())
    }

    pub(super) async fn run_errand(
        &mut self,
        names: &Names,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        errand: Errand,
        now: u64,
    ) -> ComfortResult<Reply> {
        let me = self.name_of(slot);
        match errand {
            Errand::Write(name, body) => {
                let (to, name) = names.account(&name)?;
                if to == account {
                    return Err(ComfortError::validation("that is you"));
                }
                Mailbox::BODY.check(&body)?;
                self.may_mail(account, now)?;
                self.post(account, me, to, name, body, None, 0, now);
            }
            Errand::Send(name, raw, count, gems, body) => {
                let (to, name) = names.account(&name)?;
                Mailbox::BODY.check(&body)?;
                self.hub.may_trade(account, now)?;
                if !self.hub.relations.are_friends(account, to) {
                    return Err(ComfortError::forbidden(
                        "you can send goods to friends only",
                    ));
                }
                // What was offered in a trade must not vanish meanwhile.
                if self.deal_of(account).is_some() {
                    return Err(ComfortError::conflict("Finish your trade first."));
                }
                self.may_mail(account, now)?;
                if raw == 0 && count == 0 {
                    // Only gems. They leave the purse in one entry, and the letter is
                    // stored after it. Gems are for friends, like goods.
                    let (ticket, gems) = self.ledger.gems_later(account, to, gems).await?;
                    let purse = self.ledger.bag(account).await.map_or(0, |b| b.1);
                    // The receiver is not the one who was told, so their purse is sent too.
                    let theirs = self.ledger.bag(to).await.map_or(0, |b| b.1);
                    self.sync(state, account).await?;
                    let post = Post {
                        to,
                        names: (me, name),
                        body,
                        parcel: None,
                        gems,
                    };
                    // The purse is a change of its own, so the client learns what it holds
                    // only after the entry is stored.
                    let changes = [
                        Change::Post(Box::new(post)),
                        Change::Purse(purse),
                        Change::Bag(String::new()),
                    ];
                    self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                        ticket,
                        account,
                        change,
                    }));
                    self.unconfirmed.push(Unconfirmed {
                        ticket,
                        account: to,
                        change: Change::PurseOf(to, theirs),
                    });
                    return say("");
                }
                let (ticket, parcel) = self
                    .ledger
                    .parcel_with_gems(account, to, (raw, count), gems)
                    .await?;
                // The gems left the purse in the same entry, so the client hears about the
                // purse only after the goods are stored.
                let purse = self.ledger.bag(account).await.map_or(0, |b| b.1);
                let theirs = self.ledger.bag(to).await.map_or(0, |b| b.1);
                self.sync(state, account).await?;
                let post = Post {
                    to,
                    names: (me, name),
                    body,
                    parcel: Some(parcel),
                    gems: 0,
                };
                let changes = [
                    Change::Post(Box::new(post)),
                    Change::Bag(String::new()),
                    Change::Purse(purse),
                ];
                self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                    ticket,
                    account,
                    change,
                }));
                if parcel.gems != 0 {
                    self.unconfirmed.push(Unconfirmed {
                        ticket,
                        account: to,
                        change: Change::PurseOf(to, theirs),
                    });
                }
            }
            Errand::Delete(id) => {
                let Some(mailbox) = names.mailbox(account) else {
                    return say("");
                };
                let waiting = self.ledger.parcels(account).await;
                if waits(mailbox.get(id)?, &waiting).is_some() {
                    return Err(ComfortError::conflict("Take the goods out first."));
                }
                let then = Follow {
                    account: Some(account),
                    answer: "The letter is gone.".into(),
                    ..Follow::default()
                };
                self.mail(account, then, "", move |m| m.delete(id));
            }
            Errand::Take(container, revision, id) => {
                let gone = || ComfortError::not_found("this parcel is gone");
                let container = ContainerId::new(container).ok_or_else(gone)?;
                if self.deal_of(account).is_some() {
                    return Err(ComfortError::conflict("Finish your trade first."));
                }
                let taken = self.ledger.unpack_later(account, container, revision);
                let (ticket, parcel) = taken.await?;
                // Gems that came with the goods are in the purse now, so it is told too.
                let purse = self.ledger.bag(account).await.map_or(0, |b| b.1);
                self.sync(state, account).await?;
                let changes = [
                    Change::Bag(format!("You took {}.", goods(&parcel))),
                    Change::Purse(purse),
                ];
                self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                    ticket,
                    account,
                    change,
                }));
                if id != 0 {
                    // Only a note. The ledger knows what waits.
                    self.mail(account, Follow::default(), "", move |m| m.taken(id));
                }
            }
        }
        say("")
    }

    /// Sends a letter whose goods are stored, if it has any.
    pub(super) fn posted(&mut self, account: AccountId, post: Post, now: u64) {
        let Post {
            to,
            names,
            body,
            parcel,
            gems,
        } = post;
        self.post(account, names.0, to, names.1, body, parcel, gems, now);
    }

    #[allow(clippy::too_many_arguments)]
    fn post(
        &mut self,
        from: AccountId,
        me: String,
        to: AccountId,
        name: String,
        body: String,
        parcel: Option<Parcel>,
        gems: u64,
        now: u64,
    ) {
        let what = match (&parcel, gems) {
            (Some(p), 0) => Some(goods(p)),
            (Some(p), gems) => Some(format!("{} and {gems} gems", goods(p))),
            (None, 0) => None,
            (None, gems) => Some(format!("{gems} gems")),
        };
        let (answer, notice, lost) = match &what {
            Some(goods) => (
                format!("{goods} are on the way to {name}."),
                format!("`2{me}`` sent you {goods}. Type `w/mail``."),
                "Your goods have arrived, but the letter was lost.",
            ),
            None => (
                format!("Your letter to {name} was sent."),
                format!("`2{me}`` wrote you a letter. Type `w/mail``."),
                "",
            ),
        };
        // Whoever ignores the sender gets no words, and the sender learns nothing of it. Goods
        // go to friends only, and they are told of all they get. Gems are always friends.
        if what.is_none() && self.hub.relations.ignores(to, from) {
            self.tell(from, &answer);
            return;
        }
        let then = Follow {
            account: Some(from),
            answer,
            notice: Some((to, notice)),
            now,
            ..Follow::default()
        };
        self.mail(to, then, lost, move |m| {
            let id = m.deliver(Some(from), &body, parcel, now)?;
            if gems != 0 {
                m.gems(id, gems)?;
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn drawn(sheet: ComfortResult<Sheet>) -> String {
        let (dialog, _) = sheet.unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }

    #[test]
    fn goods_can_be_taken_as_long_as_the_ledger_has_them() {
        let parcel = |container, revision| Parcel {
            container: ContainerId::new(container).unwrap(),
            revision,
            item: ItemId::new(2).unwrap(),
            count: 5,
            gems: 0,
        };
        let mut m = Mailbox::default();
        let id = m
            .deliver(None, "For you |x|", Some(parcel(7, 1)), 0)
            .unwrap();
        let names = Names::default();
        let shown = drawn(letter(&names, m.get(id).unwrap(), &[parcel(7, 1)], 5));
        assert!(
            shown.contains("|take|") && !shown.contains("|delete|"),
            "{shown}"
        );
        assert!(!shown.contains("|x|"), "{shown}");
        // Taken, and the same container has something else by now.
        for waiting in [vec![], vec![parcel(7, 3)]] {
            let shown = drawn(letter(&names, m.get(id).unwrap(), &waiting, 5));
            assert!(
                shown.contains("|delete|") && !shown.contains("|take|"),
                "{shown}"
            );
        }
        let shown = drawn(list(&names, &m, &[parcel(7, 3)], (0, true)));
        assert!(shown.contains("came without a letter") && shown.contains("NEW: Kelp"));
        let shown = drawn(list(&names, &m, &[parcel(7, 1)], (0, false)));
        assert!(!shown.contains("without a letter") && shown.contains("with 5 Dirt"));
        assert!(!shown.contains("|pack|"));
    }
}
