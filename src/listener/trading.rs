//! Trades between two players in the client's own trade window: four places for items, an
//! accept button for both, and a last question before anything moves. What counts is the
//! [`Trade`]. The window only shows it.
use super::hub::{person, say, Ask, Reply};
use super::questions::Names;
use super::*;
use crate::economy::Bundle;
use crate::gameplay::Trade;
use std::collections::BTreeSet;

/// Places in the window of the client.
const PLACES: usize = 4;
const FRESH: &str = "locked|0\nreset_locks|1\naccepted|0";

pub(super) struct Deal {
    pub with: AccountId,
    pub trade: Trade,
    /// False until the other side answers the invitation.
    pub open: bool,
    /// Who pressed accept in the window. Any change of an offer empties it.
    ready: BTreeSet<AccountId>,
    /// Both pressed it, and were asked for the last time.
    confirming: bool,
}
impl Deal {
    fn is_party(&self, by: AccountId, account: AccountId) -> bool {
        by == account || self.with == account
    }
}

/// Both sides of an open trade as one of its players sees it.
pub(super) struct DealView {
    pub mine: Bundle,
    pub theirs: Bundle,
    pub version: u32,
}

/// What a bundle holds, for people.
pub(super) fn contents(bundle: &Bundle) -> Vec<(u32, String)> {
    let items = bundle.items.iter().map(|(item, n)| {
        let raw = u32::try_from(item.get()).unwrap_or(0);
        let name = blocks::name(raw).unwrap_or("item".into());
        (raw, format!("{n} {name}"))
    });
    let money = bundle.money.values();
    items
        .chain(money.map(|n| (112, format!("{n} gems"))))
        .collect()
}
fn sentence(bundle: &Bundle) -> String {
    let all: Vec<_> = contents(bundle).into_iter().map(|(_, text)| text).collect();
    match all.is_empty() {
        true => "nothing".into(),
        false => all.join(", "),
    }
}
fn places(bundle: &Bundle) -> String {
    let line = |(item, n): (&crate::base::ItemId, &u32)| format!("add_slot|{}|{n}\n", item.get());
    bundle.items.iter().map(line).collect()
}

impl Connections {
    fn key_of(&self, account: AccountId) -> Option<AccountId> {
        let mut deals = self.hub.deals.iter();
        let mine = |(by, d): &(&AccountId, &Deal)| {
            d.is_party(**by, account) && (d.open || **by == account)
        };
        deals.find(mine).map(|(by, _)| *by)
    }
    fn partner(&self, key: AccountId, account: AccountId) -> Option<AccountId> {
        let deal = self.hub.deals.get(&key)?;
        Some(if key == account { deal.with } else { key })
    }
    /// The trade of a player that the other side has joined.
    pub(super) fn deal_of(&self, account: AccountId) -> Option<DealView> {
        let key = self.key_of(account)?;
        let other = self.partner(key, account)?;
        let deal = self.hub.deals.get(&key).filter(|d| d.open)?;
        let offer = |a| deal.trade.offered(a).cloned().unwrap_or_default();
        Some(DealView {
            mine: offer(account),
            theirs: offer(other),
            version: deal.trade.version(),
        })
    }

    fn notify(&mut self, account: AccountId, text: &str) {
        self.tell(account, text);
        if let Some(i) = self.slot_of(account) {
            self.hub.push(1 << i, crate::logon::overlay(text));
        }
    }
    fn close_window(&mut self, account: AccountId) {
        if let Some(i) = self.slot_of(account) {
            self.hub.push(1 << i, crate::logon::end_trade());
        }
    }
    /// One side of the trade in the window of a viewer.
    fn status(&mut self, state: &EngineState, viewer: AccountId, side: AccountId, body: &str) {
        let (Some(to), Some(of)) = (self.slot_of(viewer), self.slot_of(side)) else {
            return;
        };
        let Some((player, _)) = self.here(state, of) else {
            return;
        };
        let packet = crate::logon::trade_status(player.get() as i32, &self.name_of(of), body);
        self.hub.push(1 << to, packet);
    }
    /// Shows both windows after `by` changed an offer or pressed accept. The order is the one
    /// stock clients are used to: it unlocks the button of the other side again.
    fn draw(&mut self, state: &EngineState, key: AccountId, by: AccountId, pressed: Option<bool>) {
        let (Some(other), Some(deal)) = (self.partner(key, by), self.hub.deals.get(&key)) else {
            return;
        };
        let offer = |a| deal.trade.offered(a).map(places).unwrap_or_default();
        let (mine, theirs, open) = (offer(by), offer(other), deal.open);
        let accepted = u8::from(pressed == Some(true));
        self.status(
            state,
            by,
            by,
            &format!("{mine}locked|0\naccepted|{accepted}"),
        );
        if !open {
            return;
        }
        self.status(state, other, other, FRESH);
        self.status(state, other, other, "locked|0\naccepted|1");
        self.status(state, other, other, &format!("{theirs}{FRESH}"));
        let shown = format!("{mine}locked|0\nreset_locks|1\naccepted|{accepted}");
        self.status(state, other, by, &shown);
        if pressed.is_none() {
            self.status(state, by, other, &format!("{theirs}{FRESH}"));
            for account in [by, other] {
                if let Some(i) = self.slot_of(account) {
                    let packet = crate::logon::overlay("The deal has changed");
                    self.hub.push(1 << i, packet);
                }
            }
        }
    }

    /// Ends a trade before anything has moved.
    fn call_off(&mut self, key: AccountId, by: AccountId, why: &str) {
        let Some(other) = self.partner(key, by) else {
            return;
        };
        let open = self.hub.deals.remove(&key).is_some_and(|d| d.open);
        self.close_window(by);
        if open || other == key {
            self.close_window(other);
            self.notify(other, why);
        }
    }
    /// Ends the trade of a player who leaves the world, and tells the other one.
    pub(super) fn leave_trade(&mut self, slot: usize) {
        if let Some(session) = self.peers[slot].and_then(|p| p.session().ok()) {
            self.cards.close(session);
        }
        let Some(account) = self.writers[slot] else {
            return;
        };
        let deals = self.hub.deals.iter();
        let mine = deals.filter(|(by, d)| d.is_party(**by, account));
        let keys: Vec<_> = mine.map(|(by, _)| *by).collect();
        for key in keys {
            self.call_off(
                key,
                account,
                "The other player left. Nothing changed hands.",
            );
        }
    }

    /// Packets of the trade window. None if it is something else.
    pub(super) async fn window(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> Option<Arc<[u8]>> {
        let action = dialogs::field(text, "action")?;
        let known = [
            "mod_trade",
            "rem_trade",
            "trade_accept",
            "trade_cancel",
            "trade_started",
        ];
        if !known.contains(&action) {
            return None;
        }
        let number = |key| dialogs::field(text, key).and_then(|n| n.trim().parse::<u32>().ok());
        let raw = number("itemID").unwrap_or(0);
        let result = match action {
            // The client says that its window is open, which it is because of us.
            "trade_started" => Ok(()),
            _ if !self.hub.features.market => Ok(()),
            "trade_cancel" => self.stop(slot, account),
            "trade_accept" => self.press(state, account, number("status") == Some(1)),
            "rem_trade" => self.put(state, account, raw, 0),
            _ => match self.held(state, slot, raw) {
                0 => Ok(()),
                1 => self.put(state, account, raw, 1),
                most => self.ask_amount(slot, raw, most),
            },
        };
        if let Err(error) = result {
            self.hub
                .push(1 << slot, crate::logon::overlay(error.message()));
        }
        Some(Arc::from([]))
    }

    pub(super) fn held(&self, state: &EngineState, slot: usize, raw: u32) -> u32 {
        let player = self.here(state, slot);
        let player = player.and_then(|(id, _)| state.players.get(&id));
        let item = ItemId::new(raw.into());
        player
            .zip(item)
            .map_or(0, |(p, item)| p.inventory.count_of(item))
    }

    /// Sets how much of one item a player gives. Zero takes it back.
    pub(super) fn put(
        &mut self,
        state: &EngineState,
        account: AccountId,
        raw: u32,
        count: u32,
    ) -> ComfortResult<()> {
        let none = || ComfortError::not_found("you are not trading");
        let key = self.key_of(account).ok_or_else(none)?;
        let slot = self.slot_of(account).ok_or_else(none)?;
        if matches!(raw, 18 | 32) {
            return Err(ComfortError::forbidden("You'd be sorry if you lost that!"));
        }
        if count > self.held(state, slot, raw) {
            return Err(ComfortError::validation("you do not have that many"));
        }
        let item =
            ItemId::new(raw.into()).ok_or_else(|| ComfortError::validation("no such item"))?;
        let deal = self.hub.deals.get_mut(&key).ok_or_else(none)?;
        if deal.confirming {
            return Err(ComfortError::conflict(
                "the trade waits for its last answer",
            ));
        }
        let mut offer = deal.trade.offered(account).cloned().unwrap_or_default();
        let before = offer.items.get(&item).copied().unwrap_or(0);
        if count == before {
            return Ok(());
        }
        offer.items.remove(&item);
        if count > 0 {
            if offer.items.len() >= PLACES {
                return Err(ComfortError::limit_exceeded("only four kinds of items fit"));
            }
            offer.items.insert(item, count);
        }
        deal.trade.offer(account, offer)?;
        deal.ready.clear();
        let open = deal.open;
        self.draw(state, key, account, None);
        let name = blocks::name(raw).unwrap_or("item".into());
        let (what, n) = match count {
            0 => ("removed", before),
            n => ("added", n),
        };
        if let Some(other) = self.partner(key, account).filter(|_| open) {
            let me = self.name_of(slot);
            self.tell(
                other,
                &format!("`1TRADE CHANGE:`` {me} {what} `w{n}`` {name}"),
            );
        }
        Ok(())
    }

    /// The accept button of the window. Once both have pressed it, both are asked again.
    fn press(&mut self, state: &EngineState, account: AccountId, yes: bool) -> ComfortResult<()> {
        let none = || ComfortError::not_found("you are not trading");
        let key = self.key_of(account).ok_or_else(none)?;
        let deal = self.hub.deals.get_mut(&key).ok_or_else(none)?;
        if deal.confirming {
            return Ok(());
        }
        match yes {
            true => deal.ready.insert(account),
            false => deal.ready.remove(&account),
        };
        let other = if key == account { deal.with } else { key };
        if !(deal.open && deal.ready.contains(&account) && deal.ready.contains(&other)) {
            self.draw(state, key, account, Some(yes));
            return Ok(());
        }
        let nothing = |a| deal.trade.offered(a).is_none_or(Bundle::is_empty);
        let empty = nothing(account) && nothing(other);
        let full = [account, other]
            .into_iter()
            .find(|a| !self.has_room(state, *a));
        if empty || full.is_some() {
            let who = full.and_then(|a| self.slot_of(a)).map(|i| self.name_of(i));
            let why = match who {
                Some(name) => format!("{name} needs more backpack room first!"),
                None => "There is nothing to trade yet.".into(),
            };
            if let Some(deal) = self.hub.deals.get_mut(&key) {
                deal.ready.clear();
            }
            self.draw(state, key, account, Some(false));
            self.notify(account, &why);
            self.notify(other, &why);
            return Ok(());
        }
        if let Some(deal) = self.hub.deals.get_mut(&key) {
            deal.confirming = true;
        }
        for party in [account, other] {
            self.close_window(party);
            if let Some(slot) = self.slot_of(party) {
                self.show_last(slot, party);
            }
        }
        Ok(())
    }
    /// Whether everything a player would get fits into the bag, before anything leaves it.
    fn has_room(&self, state: &EngineState, account: AccountId) -> bool {
        let (Some(view), Some(slot)) = (self.deal_of(account), self.slot_of(account)) else {
            return false;
        };
        let player = self.here(state, slot);
        let Some(player) = player.and_then(|(id, _)| state.players.get(&id)) else {
            return false;
        };
        let mut bag = player.inventory.clone();
        view.theirs.items.iter().all(|(item, n)| {
            bag.count_of(*item) + n <= ledger::CAPACITY
                && bag.try_add(&state.items, *item, *n as u16).is_ok()
        })
    }

    fn stop(&mut self, slot: usize, account: AccountId) -> ComfortResult<()> {
        if let Some(key) = self.key_of(account) {
            let text = format!("{} has canceled the trade", self.name_of(slot));
            self.call_off(key, account, &text);
        }
        Ok(())
    }

    pub(super) async fn trade(
        &mut self,
        names: &Names,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        intent: Ask,
    ) -> ComfortResult<Reply> {
        let none = || ComfortError::not_found("you are not trading");
        match intent {
            Ask::Trade(name) => {
                let (other, name) = names.account(&name)?;
                let name = name.to_string();
                self.invite(state, slot, account, (other, name)).await
            }
            Ask::LeaveTrade => {
                self.key_of(account).ok_or_else(none)?;
                self.stop(slot, account)?;
                say("Trade ended.")
            }
            Ask::Give(dirt, rock, credits) => {
                let key = self.key_of(account).ok_or_else(none)?;
                let deal = self.hub.deals.get_mut(&key).ok_or_else(none)?;
                if deal.confirming {
                    return Err(ComfortError::conflict(
                        "the trade waits for its last answer",
                    ));
                }
                let parcel = ledger::Ledger::parcel(dirt, rock, credits);
                let text = format!("gives {}", sentence(&parcel));
                let version = deal.trade.offer(account, parcel)?;
                deal.ready.clear();
                let open = deal.open;
                self.draw(state, key, account, None);
                let text = format!("{text}. To agree type /trade accept {version}.");
                if let Some(other) = self.partner(key, account).filter(|_| open) {
                    let me = self.name_of(slot);
                    self.tell(other, &format!("{me} {text}"));
                }
                say(format!("You: {text}"))
            }
            Ask::AcceptTrade(version) => self.agree(state, slot, account, version).await,
            _ => say(""),
        }
    }

    async fn invite(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (other, name): (AccountId, String),
    ) -> ComfortResult<Reply> {
        let there = self.slot_of(other).and_then(|i| self.here(state, i));
        let here = self.here(state, slot);
        let (Some((them, theirs)), Some((_, mine))) = (there, here) else {
            return Err(ComfortError::not_found("this player is not here"));
        };
        if theirs != mine || other == account {
            return Err(ComfortError::not_found("this player is not here"));
        }
        let start = crate::logon::start_trade(&name, them.get() as i32);
        let me = self.name_of(slot);
        // Answering an invitation opens the trade.
        if let Some(d) = self.hub.deals.get_mut(&other).filter(|d| d.with == account) {
            let first = !std::mem::replace(&mut d.open, true);
            self.hub.push(1 << slot, start);
            self.draw(state, other, other, None);
            self.draw(state, other, account, None);
            if first {
                self.tell(other, &format!("{me} joined the trade."));
            }
            return say(format!("Trading with {name}."));
        }
        // The window of a trade that goes on, opened again.
        if self
            .hub
            .deals
            .get(&account)
            .is_some_and(|d| d.with == other)
        {
            self.hub.push(1 << slot, start);
            self.draw(state, account, account, None);
            return say("");
        }
        let busy = |(by, d): (&AccountId, &Deal)| {
            d.is_party(*by, account) || (d.open && d.is_party(*by, other))
        };
        if self.hub.deals.iter().any(busy) {
            return Err(ComfortError::conflict("one of you is already trading"));
        }
        let sides = [
            (account, self.ledger.bag_id(account).await?),
            (other, self.ledger.bag_id(other).await?),
        ];
        let id = format!("{:016x}", accounts::random_id()?.get());
        let deal = Deal {
            with: other,
            trade: Trade::new(&id, sides[0], sides[1])?,
            open: false,
            ready: BTreeSet::new(),
            confirming: false,
        };
        self.hub.deals.insert(account, deal);
        self.hub.push(1 << slot, start);
        // Somebody who ignores this player hears nothing, and the player learns nothing.
        if !self.hub.relations.ignores(other, account) {
            let from = self.native_names[slot].clone().unwrap_or_default();
            let from = person(&from);
            self.tell(
                other,
                &format!("`#TRADE ALERT:`` `w{me}`` wants to trade with you! To start, use the `wWrench`` on that person, or type `w/trade {from}``."),
            );
            if let Some(i) = self.slot_of(other) {
                let sound = crate::logon::sound(them.get() as i32, "audio/cash_register.wav");
                self.hub.push(1 << i, sound);
            }
        }
        say(format!("{name} was invited."))
    }

    /// The last answer. The second one moves everything at once, or nothing.
    async fn agree(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        version: u32,
    ) -> ComfortResult<Reply> {
        let none = || ComfortError::not_found("you are not trading");
        let key = self.key_of(account).ok_or_else(none)?;
        let other = self.partner(key, account).ok_or_else(none)?;
        let deal = self.hub.deals.get_mut(&key).ok_or_else(none)?;
        if !deal.open {
            return Err(ComfortError::conflict("the other player has not answered"));
        }
        if !deal.trade.accept(account, version)? {
            self.notify(other, "Trade accepted by other player, waiting for you");
            return say("Trade accepted, waiting for other player to accept");
        }
        let deal = self.hub.deals.remove(&key).ok_or_else(none)?;
        let given = |a| deal.trade.offered(a).map(sentence).unwrap_or_default();
        let (mine, theirs) = (given(account), given(other));
        let result = self.ledger.settle_trade(&deal.trade).await;
        self.hub.counts.market += 1;
        for party in [account, other] {
            self.close_window(party);
            self.refresh(state, party).await?;
        }
        if result.is_err() {
            let text = "The trade failed and nothing was exchanged.";
            self.notify(other, text);
            self.notify(account, text);
            return result.and_then(|()| say(""));
        }
        let (me, them) = (
            self.name_of(slot),
            self.slot_of(other)
                .map_or("Someone".into(), |i| self.name_of(i)),
        );
        if let Some((_, world)) = self.here(state, slot) {
            for text in [
                format!("`1{them} traded {theirs} to {me}.``"),
                format!("`1{me} traded {mine} to {them}.``"),
            ] {
                self.show(state, &world, &crate::logon::console(&text));
            }
        }
        for (who, with, gave, got) in [
            (account, &them, &mine, &theirs),
            (other, &me, &theirs, &mine),
        ] {
            let line = format!("Traded {gave} to {with} for {got}.");
            self.hub.diaries.traded(who, line);
        }
        self.hub.diaries_due = Some(Instant::now());
        self.notify(other, "Trade complete.");
        self.notify(account, "Trade complete.");
        say("")
    }
}
