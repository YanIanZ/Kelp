//! Dialogs of Kelp UI for players: the profile and the trade. A card only shows what the
//! server knows and types commands for the player. All rules stay with the commands.
use super::hub::DealView;
use super::menus::Place;
use super::*;
use crate::base::SessionId;
use crate::dialogs::{
    render::{parse_response, NativeRenderer, Renderer},
    Button, ButtonKind, Dialog, DialogBuilder, DialogSessions, DialogTheme, Next, NoticeKind,
    Outcome, Rejection, Tone,
};
use crate::permissions::WorldAction;
use crate::text::{RichText, TextColor};

/// A trade may take a while. The token of a card is replaced with every change.
const TTL_MS: u64 = 30 * 60_000;
/// Nobody can open cards on somebody else's screen more often.
const REQUEST_EVERY_MS: u64 = 5_000;
pub(super) const DOOR: u32 = 6;
pub(super) const FIST: u32 = 18;
pub(super) const WRENCH: u32 = 32;
/// Pictures beside facts in the player menu.
const HOME: u32 = 12;
const LOCK: u32 = 242;
const GEMS: u32 = 112;
/// Shown for credits, which are no item.
const CREDITS: u32 = 32;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum View {
    Profile(String),
    Request(String),
    Trade,
    /// Never replaced from outside, so that nobody loses what they type.
    Amounts,
    /// The version whose content was shown.
    Final(u32),
    Over,
    Menu(menus::Steps),
}

pub(super) struct Cards {
    sessions: DialogSessions<View>,
    request_after: [u64; LIMIT],
}

impl Default for Cards {
    fn default() -> Self {
        Self {
            sessions: DialogSessions::new(TTL_MS),
            request_after: [0; LIMIT],
        }
    }
}

impl Cards {
    pub(super) fn close(&mut self, session: SessionId) {
        self.sessions.close(session);
    }
}

pub(super) struct Person {
    pub name: String,
    pub world: String,
    pub role: &'static str,
    pub worlds: usize,
    /// In the same world, this player included.
    pub people: usize,
    pub own: Option<Own>,
    /// None without chat and friends.
    pub friend: Option<bool>,
    pub trades: bool,
    /// The viewer may move this player in the world.
    pub manages: bool,
}
/// Only for the player's own profile.
pub(super) struct Own {
    pub dirt: u32,
    pub rock: u32,
    pub credits: i32,
    pub friends: usize,
    /// Slots of the bag that are in use.
    pub kinds: usize,
    pub home: Option<String>,
    pub at: (i32, i32),
}

/// The buttons of the player menu, in the order of Wureta. Some features do not exist yet.
/// Their buttons are there all the same and say so.
const TILES: [(&str, &str, &str); 16] = [
    (
        "status",
        "Online status",
        "interface/large/gui_wrench_online_status_1green.rttex",
    ),
    (
        "billboard",
        "Billboard",
        "interface/large/gui_wrench_edit_billboard.rttex",
    ),
    (
        "wardrobe",
        "Wardrobe",
        "interface/large/gui_wrench_wardrobe.rttex",
    ),
    (
        "diary",
        "Seed diary",
        "interface/large/gui_wrench_seed_diary.rttex",
    ),
    (
        "notebook",
        "Notebook",
        "interface/large/gui_wrench_notebook.rttex",
    ),
    (
        "goals",
        "Goals and quests",
        "interface/large/gui_wrench_goals_quests.rttex",
    ),
    (
        "bonus",
        "Daily bonus",
        "interface/large/gui_wrench_daily_bonus_active.rttex",
    ),
    (
        "worlds",
        "My worlds",
        "interface/large/gui_wrench_my_worlds.rttex",
    ),
    (
        "achievements",
        "Achievements",
        "interface/large/gui_wrench_achievements.rttex",
    ),
    (
        "growmojis",
        "Growmojis",
        "interface/large/gui_wrench_growmojis.rttex",
    ),
    (
        "missions",
        "Marvelous missions",
        "interface/large/gui_wrench_marvelous_missions.rttex",
    ),
    ("titles", "Titles", "interface/large/gui_wrench_title.rttex"),
    (
        "market",
        "Trades and market",
        "interface/large/gui_wrench_trades.rttex",
    ),
    (
        "pets",
        "Battle pets",
        "interface/large/gui_wrench_battle_pets.rttex",
    ),
    (
        "style",
        "Wrench style",
        "interface/large/gui_wrench_customization.rttex",
    ),
    (
        "bank",
        "Lock storage",
        "interface/large/gui_wrench_auction.rttex",
    ),
];
/// The label of a button of the player menu.
fn tile(action: &str) -> Option<&'static str> {
    TILES.iter().find(|t| t.0 == action).map(|t| t.1)
}

fn item(raw: u32) -> ComfortResult<ItemId> {
    ItemId::new(raw.into()).ok_or_else(|| ComfortError::internal("item of a card"))
}

pub(super) fn card(id: &str, title: &str, icon: u32) -> ComfortResult<DialogBuilder> {
    Ok(Dialog::new(id)
        .title(RichText::default().colored(title, TextColor::White))
        .icon(item(icon)?)
        .theme(DialogTheme::KELP))
}

pub(super) fn act(action: &str, label: &str, tone: Tone) -> Button {
    Button::new(action, label, ButtonKind::Action).tone(tone)
}

fn row(name: &str, value: impl ToString, color: TextColor) -> RichText {
    RichText::new(format!("{name}  ")).colored(value.to_string(), color)
}

pub(super) fn profile(p: &Person) -> ComfortResult<Dialog> {
    match &p.own {
        Some(own) => own_menu(p, own),
        None => other_menu(p),
    }
}

/// The player menu, with the parts and the order of Wureta.
fn own_menu(p: &Person, own: &Own) -> ComfortResult<Dialog> {
    let (x, y) = own.at;
    let people = match p.people {
        1 => "only you".into(),
        n => format!("{n} players"),
    };
    let tiles = |d: DialogBuilder| {
        TILES.iter().fold(d, |d, (action, label, image)| {
            d.push_button(act(action, label, Tone::Unset).picture(image))
        })
    };
    let value = |name: &str, value: String| row(name, value, TextColor::White);
    card("card.profile", &p.name, FIST)?
        .text(row("This is you. Here you are", p.role, TextColor::Green))
        .spacer()
        .row(tiles)
        .entry(
            item(DOOR)?,
            value("World", format!("{} ({x}, {y}), {people}", p.world)),
        )
        .entry(
            item(HOME)?,
            value(
                "Home",
                own.home.clone().unwrap_or("none, type /sethome".into()),
            ),
        )
        .entry(item(LOCK)?, value("Worlds owned", p.worlds.to_string()))
        .entry(
            item(2)?,
            value(
                "Backpack",
                format!("{} of {} slots used", own.kinds, ledger::SLOTS),
            ),
        )
        .entry(
            item(GEMS)?,
            row("Test credits", own.credits, TextColor::Yellow),
        )
        .when(p.friend.is_some(), |d| {
            d.text(value("Friends", own.friends.to_string()))
        })
        .spacer()
        .when(p.friend.is_some(), |d| {
            d.push_button(act("friends", "Friends", Tone::Plain))
        })
        .push_button(act("menu", "Kelp menu", Tone::Plain))
        .close_button("Continue")
        .build()
}

fn other_menu(p: &Person) -> ComfortResult<Dialog> {
    let relation = match p.friend {
        Some(true) => "Your friend",
        _ => "Player in your world",
    };
    let plain = |d: DialogBuilder, action: &str, label: &str| {
        d.push_button(act(action, label, Tone::Plain))
    };
    card("card.profile", &p.name, FIST)?
        .text(row(relation, p.role, TextColor::Green))
        .entry(item(LOCK)?, row("Worlds owned", p.worlds, TextColor::White))
        .spacer()
        .when(p.trades, |d| {
            d.push_button(act("trade", "Trade", Tone::Primary))
        })
        .when(p.friend.is_some(), |d| plain(d, "message", "Send Message"))
        .when(p.manages, |d| {
            let d = d.push_button(act("kick", "Kick", Tone::Danger));
            plain(d, "pull", "Pull").push_button(act("worldban", "World Ban", Tone::Danger))
        })
        .when(p.friend == Some(false), |d| {
            d.push_button(act("friend", "Add as friend", Tone::Primary))
        })
        .when(p.friend == Some(true), |d| {
            d.push_button(act("unfriend", "Remove friend", Tone::Danger))
        })
        .when(p.friend.is_some(), |d| {
            plain(d, "ignore", "Ignore Player").push_button(act(
                "report",
                "Report Player",
                Tone::Danger,
            ))
        })
        .spacer()
        .push_button(act("menu", "Kelp menu", Tone::Plain))
        .close_button("Continue")
        .build()
}

fn request(from: &str) -> ComfortResult<Dialog> {
    card("card.request", "Trade request", WRENCH)?
        .text(format!("{from} wants to trade with you."))
        .text("You both see and accept everything before anything moves.")
        .spacer()
        .push_button(act("open", "Open trade", Tone::Primary))
        .push_button(act("decline", "Decline", Tone::Plain))
        .close_button("Later")
        .build()
}

type Offer = (u32, u32, u64);
fn goods(
    d: DialogBuilder,
    offer: Offer,
    sign: &str,
    color: TextColor,
) -> ComfortResult<DialogBuilder> {
    let (dirt, rock, credits) = offer;
    let rows = [
        (2, "Dirt", u64::from(dirt)),
        (10, "Rock", u64::from(rock)),
        (CREDITS, "Test credits", credits),
    ];
    let mut d = d.when(offer == (0, 0, 0), |d| d.text("Nothing yet."));
    for (icon, name, n) in rows.into_iter().filter(|(_, _, n)| *n > 0) {
        d = d.entry(item(icon)?, row(name, format!("{sign}{n}"), color));
    }
    Ok(d)
}
fn both(d: DialogBuilder, deal: &DealView) -> ComfortResult<DialogBuilder> {
    let d = d.header("You get");
    let d = goods(d, deal.theirs, "+", TextColor::Green)?.header("You give");
    goods(d, deal.mine, "-", TextColor::Red)
}

fn trade(deal: &DealView) -> ComfortResult<Dialog> {
    let them = &deal.name;
    let empty = deal.mine == (0, 0, 0) && deal.theirs == (0, 0, 0);
    let state = match (deal.accepted, deal.they_accepted) {
        (true, _) => format!("You accepted. Waiting for {them}."),
        (_, true) => format!("{them} accepted. Check it and accept too."),
        _ => "Neither of you has accepted yet.".into(),
    };
    let d =
        card("card.trade", &format!("Trade with {them}"), WRENCH)?.when(deal.they_changed, |d| {
            d.notice(
                NoticeKind::Warning,
                format!("{them} changed the offer. Check it before you accept."),
            )
        });
    both(d, deal)?
        .spacer()
        .text(state)
        .push_button(act("amounts", "Change what I give", Tone::Plain))
        .when(!deal.accepted && !empty, |d| {
            d.push_button(act("check", "Accept offer", Tone::Primary))
        })
        .push_button(act("cancel", "Cancel trade", Tone::Danger))
        .close_button("Hide")
        .build()
}

fn amounts(deal: &DealView, own: &Own) -> ComfortResult<Dialog> {
    let (dirt, rock, credits) = deal.mine;
    let most = |n: u32| i64::from(n.min(200));
    let money = i64::from(own.credits.max(0));
    card("card.amounts", "What do you give?", WRENCH)?
        .text(format!(
            "You have {} Dirt, {} Rock and {} test credits.",
            own.dirt, own.rock, own.credits
        ))
        .number(
            "dirt",
            "Dirt",
            i64::from(dirt).min(most(own.dirt)),
            0,
            most(own.dirt),
        )
        .number(
            "rock",
            "Rock",
            i64::from(rock).min(most(own.rock)),
            0,
            most(own.rock),
        )
        .number(
            "credits",
            "Test credits",
            (credits as i64).min(money),
            0,
            money,
        )
        .push_button(Button::new("give", "Offer this", ButtonKind::Submit).tone(Tone::Primary))
        .push_button(act("return", "Back", Tone::Plain))
        .close_button("Hide")
        .build()
}

fn last(deal: &DealView) -> ComfortResult<Dialog> {
    both(card("card.final", "Last check", WRENCH)?, deal)?
        .spacer()
        .notice(
            NoticeKind::Warning,
            format!("Once {} confirms too, this cannot be undone.", deal.name),
        )
        .push_button(act("confirm", "Confirm trade", Tone::Primary))
        .push_button(act("return", "Go back", Tone::Plain))
        .close_button("Hide")
        .build()
}

fn over(kind: NoticeKind, text: &str) -> ComfortResult<Dialog> {
    card("card.over", "Trade", WRENCH)?
        .notice(kind, text)
        .close_button("OK")
        .build()
}

impl Connections {
    fn card_session(&self, slot: usize) -> Option<SessionId> {
        self.peers[slot]?.session().ok()
    }

    /// Shows a card on the screen of a player, also without a request from them.
    fn show_card(&mut self, slot: usize, dialog: ComfortResult<Dialog>, view: View) {
        let (Some(session), Ok(dialog)) = (self.card_session(slot), dialog) else {
            eprintln!("qa card not shown slot={slot}");
            return;
        };
        let now = ledger::now_ms();
        self.cards.sessions.open(session, dialog, view, now);
        self.push_card(slot, session);
    }
    fn push_card(&mut self, slot: usize, session: SessionId) {
        let Some((dialog, token)) = self.cards.sessions.current(session) else {
            return;
        };
        match NativeRenderer.render(dialog, token) {
            Ok(markup) => {
                let packet = crate::logon::dialog(&markup);
                self.hub.answer(slot, packet.into());
            }
            Err(error) => eprintln!("qa card not drawn: {}", error.message()),
        }
    }
    fn view(&self, session: SessionId) -> Option<View> {
        self.cards.sessions.state(session).cloned()
    }

    pub(super) fn own(&self, state: &EngineState, slot: usize) -> Option<Own> {
        let (player, _) = self.here(state, slot)?;
        let actor = state.players.get(&player)?;
        let (bag, body) = (&actor.inventory, &actor.body);
        let count = |raw| ItemId::new(raw).map_or(0, |id| bag.count_of(id));
        let account = self.writers[slot]?;
        Some(Own {
            dirt: count(2),
            rock: count(10),
            credits: self.shops[slot].credits,
            friends: self.hub.friends(account),
            kinds: bag.slots().iter().flatten().count(),
            home: self.points[slot].as_ref().map(|p| p.world.as_str().into()),
            at: (
                (body.x + body.width / 2.) as i32,
                (body.y + body.height / 2.) as i32,
            ),
        })
    }

    /// Opens the profile of a player in the same world. Others are not found.
    pub(super) async fn show_profile(
        &mut self,
        state: &EngineState,
        slot: usize,
        name: &str,
    ) -> ComfortResult<()> {
        let missing = || ComfortError::not_found("this player is not here");
        let (_, world) = self.here(state, slot).ok_or_else(missing)?;
        let target = (0..LIMIT)
            .find(|&i| {
                let named = self.native_names[i].as_deref();
                named.is_some_and(|n| n.eq_ignore_ascii_case(name))
                    && self.here(state, i).is_some_and(|(_, w)| w == world)
            })
            .ok_or_else(missing)?;
        let (Some(me), Some(them)) = (self.writers[slot], self.writers[target]) else {
            return Err(missing());
        };
        let myself = me == them;
        let (role, manages) = match self.ledger.land(&world).await {
            Some(land) => {
                let list = &land.access;
                let above = list.level(me) > list.level(them);
                let manages = above && list.allows(me, WorldAction::ManageAccess);
                (list.level(them).role(), manages)
            }
            None => ("visitor", false),
        };
        let person = Person {
            name: self.native_names[target].clone().unwrap_or_default(),
            world: world.as_str().into(),
            role,
            worlds: self.directory.owned(them, myself),
            people: state
                .players
                .values()
                .filter(|p| p.world_id == world)
                .count(),
            own: self.own(state, slot).filter(|_| myself),
            friend: self
                .hub
                .features
                .social
                .then(|| self.hub.are_friends(me, them)),
            trades: self.hub.features.market,
            manages,
        };
        let view = View::Profile(person.name.clone());
        self.show_card(slot, profile(&person), view);
        Ok(())
    }

    /// Whether somebody else may open a card on the screen of this player now.
    fn may_interrupt(&mut self, slot: usize) -> bool {
        let now = ledger::now_ms();
        let free = now >= self.cards.request_after[slot];
        if free {
            self.cards.request_after[slot] = now + REQUEST_EVERY_MS;
        }
        free
    }
    /// Asks a player to trade. Without a card if there was one a moment ago.
    pub(super) fn show_request(&mut self, slot: usize, from: &str) {
        if self.may_interrupt(slot) {
            self.show_card(slot, request(from), View::Request(from.into()));
        }
    }
    /// Shows a page to a player who did not ask for it. Trades are not covered up.
    pub(super) fn show_offer(&mut self, slot: usize, sheet: ComfortResult<menus::Sheet>) {
        let busy = self.card_session(slot).and_then(|s| self.view(s));
        let trades = matches!(busy, Some(View::Trade | View::Amounts | View::Final(_)));
        let Ok((dialog, view)) = sheet.and_then(menus::Sheet::finish) else {
            return;
        };
        if !trades && self.may_interrupt(slot) {
            self.show_card(slot, Ok(dialog), view);
        }
    }
    /// Makes a page the current one and returns its packet.
    pub(super) fn turn_to(&mut self, slot: usize, sheet: menus::Sheet) -> ComfortResult<Arc<[u8]>> {
        let gone = || ComfortError::not_found("player");
        let session = self.card_session(slot).ok_or_else(gone)?;
        let (dialog, view) = sheet.finish()?;
        let sessions = &mut self.cards.sessions;
        sessions.open(session, dialog, view, ledger::now_ms());
        let (dialog, token) = sessions.current(session).ok_or_else(gone)?;
        let markup = NativeRenderer.render(dialog, token)?;
        Ok(crate::logon::dialog(&markup).into())
    }

    /// Shows the current offers to one player, unless they are typing amounts.
    pub(super) fn show_trade(&mut self, slot: usize) {
        let typing = self
            .card_session(slot)
            .and_then(|s| self.view(s))
            .is_some_and(|v| v == View::Amounts);
        if typing {
            return;
        }
        if let Some(deal) = self.writers[slot].and_then(|a| self.deal_of(a)) {
            self.show_card(slot, trade(&deal), View::Trade);
        }
    }
    pub(super) fn show_over(&mut self, slot: usize, kind: NoticeKind, text: &str) {
        self.show_card(slot, over(kind, text), View::Over);
    }

    /// `action|wrench` names the player that was selected.
    pub(super) async fn wrenched(
        &mut self,
        state: &EngineState,
        slot: usize,
        text: &str,
    ) -> Arc<[u8]> {
        let selected = dialogs::field(text, "netid").and_then(|n| n.trim().parse::<u64>().ok());
        let name = (0..LIMIT)
            .find(|&i| {
                let id = self.here(state, i).map(|(player, _)| player.get());
                id.is_some() && id == selected
            })
            .and_then(|i| self.native_names[i].clone());
        if let Some(name) = name {
            // A player who has just left is not an error.
            let _ = self.show_profile(state, slot, &name).await;
        }
        Arc::from([])
    }

    /// Answers a card. None if the packet belongs to another dialog.
    pub(super) async fn answer_card(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> Option<ComfortResult<Arc<[u8]>>> {
        if dialogs::field(text, "action") != Some("dialog_return") {
            return None;
        }
        let session = self.card_session(slot)?;
        let name = dialogs::field(text, "dialog_name");
        let (dialog, token) = self.cards.sessions.current(session)?;
        if Some(token) != name {
            return None;
        }
        // Clients also send fields that nobody asked for.
        let asked: Vec<_> = dialog.inputs().map(|i| i.name.clone()).collect();
        let nothing = || Some(Ok(Arc::from([])));
        let now = ledger::now_ms();
        let Ok(mut response) = parse_response(text) else {
            self.push_card(slot, session);
            return nothing();
        };
        response.fields.retain(|key, _| asked.contains(key));
        let answer = self
            .cards
            .sessions
            .respond(session, &response, now, |_| false);
        let sent = match answer {
            Ok(Outcome::Submitted(sent)) => sent,
            Err(Rejection::Invalid(_)) => {
                self.push_card(slot, session);
                return nothing();
            }
            _ => return nothing(),
        };
        let view = (*sent.state).clone();
        // Every answer uses up its card. The next one shows what is true then.
        let _ = self.cards.sessions.finish(&sent, Next::Close, now);
        if let View::Menu(steps) = &view {
            let step = steps.get(&sent.action)?;
            let step = (step, &sent.values);
            return Some(
                self.follow_step(store, state, slot, account, step, now)
                    .await,
            );
        }
        if let (View::Profile(name), action) = (&view, sent.action.as_str()) {
            let place = match action {
                "message" => Some(Place::Message(name.clone())),
                "report" => Some(Place::Report(name.clone())),
                "menu" => Some(Place::Home),
                "friends" => Some(Place::Friends(0)),
                "worlds" => Some(Place::Worlds(0)),
                "wardrobe" if self.ledger.sells_blocks() => Some(Place::Wardrobe(0, None)),
                "market" if self.hub.features.market => Some(Place::Market),
                _ => None,
            };
            if let Some(place) = place {
                let step = (&menus::Step::Go(place), &sent.values);
                return Some(
                    self.follow_step(store, state, slot, account, step, now)
                        .await,
                );
            }
        }
        if let (View::Profile(_), Some(label)) = (&view, tile(&sent.action)) {
            return Some(menus::later(label).and_then(|sheet| self.turn_to(slot, sheet)));
        }
        let line = match (&view, sent.action.as_str()) {
            (View::Profile(name), "pull") => format!("/pull {name}"),
            (View::Profile(name), "kick") => format!("/kick {name}"),
            (View::Profile(name), "worldban") => format!("/world ban {name}"),
            (View::Profile(name), "ignore") => format!("/ignore {name}"),
            (View::Profile(name), "friend") => format!("/friend {name}"),
            (View::Profile(name), "unfriend") => format!("/unfriend {name}"),
            (View::Profile(name) | View::Request(name), "trade" | "open") => {
                format!("/trade with {name}")
            }
            (View::Request(_), "decline") => {
                self.decline_trade(account);
                return nothing();
            }
            (View::Trade, "amounts") => {
                if let (Some(deal), Some(own)) = (self.deal_of(account), self.own(state, slot)) {
                    self.show_card(slot, amounts(&deal, &own), View::Amounts);
                }
                return nothing();
            }
            (View::Trade, "check") => {
                if let Some(deal) = self.deal_of(account) {
                    let view = View::Final(deal.version);
                    self.show_card(slot, last(&deal), view);
                }
                return nothing();
            }
            (View::Trade, "cancel") => "/trade cancel".into(),
            (View::Amounts, "give") => {
                let n = |name| sent.values.number(name).unwrap_or(0);
                format!("/trade give {} {} {}", n("dirt"), n("rock"), n("credits"))
            }
            (View::Final(version), "confirm") => format!("/trade accept {version}"),
            _ => {
                self.show_trade(slot);
                return nothing();
            }
        };
        let reply = self.typed(store, state, slot, account, &line, now).await;
        // A refused command leaves the trade as it was, so its card comes back.
        let closed = self.cards.sessions.current(session).is_none();
        if closed && matches!(view, View::Amounts | View::Final(_)) {
            self.show_trade(slot);
        }
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deal() -> DealView {
        DealView {
            name: "Bravo".into(),
            mine: (40, 0, 0),
            theirs: (0, 12, 5),
            accepted: false,
            they_accepted: false,
            they_changed: false,
            version: 3,
        }
    }
    fn drawn(dialog: ComfortResult<Dialog>) -> String {
        NativeRenderer.render(&dialog.unwrap(), "kd_1").unwrap()
    }
    fn person(own: bool, friend: Option<bool>) -> Person {
        Person {
            name: "Bravo".into(),
            world: "HARBOR".into(),
            role: "builder",
            worlds: 2,
            people: 1,
            own: own.then_some(Own {
                dirt: 7,
                rock: 3,
                credits: 85,
                friends: 1,
                kinds: 4,
                home: None,
                at: (3, 4),
            }),
            friend,
            trades: true,
            manages: false,
        }
    }

    #[test]
    fn profiles_of_others_hide_bag_and_balance() {
        let own = drawn(profile(&person(true, Some(false))));
        for shown in ["4 of 36", "`985``", "This is you.", "Friends", "(3, 4)"] {
            assert!(own.contains(shown), "{shown}: {own}");
        }
        assert!(!own.contains("|trade|") && !own.contains("|friend|"));
        let other = drawn(profile(&person(false, Some(false))));
        // Every tile is a picture in one row and has a page behind it.
        for (action, label, image) in TILES {
            let button = format!("add_custom_button|{action}|image:{image};image_size:400,260;");
            assert!(own.contains(&button), "{button}: {own}");
            assert_eq!(tile(action), Some(label));
            assert!(drawn(menus::later(label).unwrap().finish().map(|p| p.0)).contains("|back|"));
        }
        for hidden in ["Backpack", "Home", "credits", "`985", "Friends", "(3, 4)"] {
            assert!(!other.contains(hidden), "{hidden}: {other}");
        }
        assert!(other.contains("add_button|friend|") && other.contains("|trade|"));
        let friend = drawn(profile(&person(false, Some(true))));
        assert!(friend.contains("|unfriend|") && !friend.contains("|friend|"));
        assert!(!friend.contains("|kick|") && !own.contains("|report|"));
        let mut guest = person(false, Some(false));
        guest.manages = true;
        assert!(drawn(profile(&guest)).contains("|kick|"));
    }

    #[test]
    fn a_trade_shows_both_sides_and_asks_twice() {
        let open = drawn(trade(&deal()));
        for shown in ["+12", "+5", "-40", "|check|", "|cancel|"] {
            assert!(open.contains(shown), "{shown}: {open}");
        }
        assert!(!open.contains("confirm"));
        assert!(drawn(last(&deal())).contains("|confirm|"));
        let mut changed = deal();
        changed.they_changed = true;
        assert!(drawn(trade(&changed)).contains("changed the offer"));
        let mut accepted = deal();
        accepted.accepted = true;
        assert!(!drawn(trade(&accepted)).contains("|check|"));
        let mut empty = deal();
        (empty.mine, empty.theirs) = ((0, 0, 0), (0, 0, 0));
        assert!(!drawn(trade(&empty)).contains("|check|"));
    }

    #[test]
    fn nobody_can_offer_more_than_they_have() {
        let own = person(true, None).own.unwrap();
        let form = amounts(&deal(), &own).unwrap();
        let mut sessions = DialogSessions::new(TTL_MS);
        let session = SessionId::new(1).unwrap();
        for (typed, allowed) in [("7", true), ("8", false), ("-1", false), ("x", false)] {
            sessions.open(session, form.clone(), View::Amounts, 0);
            let token = sessions.current(session).unwrap().1.to_owned();
            let packet = format!(
                "action|dialog_return\ndialog_name|{token}\nbuttonClicked|give\ndirt|{typed}\nrock|0\ncredits|0"
            );
            let answer = sessions.respond(session, &parse_response(&packet).unwrap(), 1, |_| false);
            assert_eq!(
                matches!(answer, Ok(Outcome::Submitted(_))),
                allowed,
                "{typed}"
            );
        }
    }
}
