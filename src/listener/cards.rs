//! Dialogs of Kelp UI for players: the profile and the trade. A card only shows what the
//! server knows and types commands for the player. All rules stay with the commands.
use super::menus::Place;
use super::trading::{contents, DealView};
use super::*;
use crate::base::SessionId;
use crate::dialogs::{
    render::{parse_response, NativeRenderer, Renderer},
    Button, ButtonKind, Dialog, DialogBuilder, DialogSessions, DialogTheme, Next, Outcome,
    Rejection, Tone,
};
use crate::permissions::WorldAction;
use crate::players::Presence;
use crate::text::{RichText, TextColor};

/// A trade may take a while. The token of a card is replaced with every change.
const TTL_MS: u64 = 30 * 60_000;
/// Nobody can open cards on somebody else's screen more often.
const REQUEST_EVERY_MS: u64 = 5_000;
pub(super) const DOOR: u32 = 6;
pub(super) const FIST: u32 = 18;
pub(super) const WRENCH: u32 = 32;
/// Pictures beside facts in the player menu.

#[derive(Clone, Debug, PartialEq)]
pub(super) enum View {
    Profile(String),
    /// How much of an item to put into the trade.
    Amount(u32),
    /// How much of an item to drop, or to destroy.
    Part {
        raw: u32,
        trash: bool,
    },
    /// What an item is. Nothing can be answered.
    About,
    /// What to write on a sign.
    Sign(signs::Sign),
    /// A board or mailbox, as it was shown.
    Board(signs::Sign, boards::Board),
    Dice(signs::Sign),
    /// Something with goods in it, as it was shown.
    Case(signs::Sign, cases::Case),
    /// How much of an item to give.
    Gift(signs::Sign, u32),
    /// A machine, as it was shown.
    Vend(signs::Sign, vending::Vend),
    /// How much of an item to put into a machine.
    Filling(signs::Sign, u32),
    /// Whether to buy so many packs.
    Paying(signs::Sign, vending::Offer, u32),
    /// A box, the words that were looked for, and the page.
    Locker(signs::Sign, String, usize),
    /// How much of an item to put into a box, or to take out.
    Storing(signs::Sign, u32),
    Taking(signs::Sign, u32),
    /// The page of an oven or a recipe, and the question how hot.
    Oven(signs::Sign),
    Heat(signs::Sign, u16),
    /// The pattern book of a sewing machine at a page, and the question for a stitch.
    Sewing(signs::Sign, usize),
    Stitch(signs::Sign, u16),
    /// The recipes of a machine that mixes, at a page.
    Mixer(signs::Sign, usize),
    /// The page of an anvil or a forge.
    Anvil(signs::Sign),
    /// The page of a silkworm.
    Worm(signs::Sign),
    /// The page of a cage, whether to use an item on it, and whether to set its pet free.
    Cage(signs::Sign),
    Caging(signs::Sign, u16),
    Freeing(signs::Sign),
    /// The page of a Chemsynth Processor.
    Synth(signs::Sign),
    /// A lock as it was shown, and the players who could be added.
    Lock(signs::Sign, crate::worlds::Area, Vec<(AccountId, String)>),
    /// A door that asks for its password, and a gateway with the ways that were shown.
    Password(signs::Sign),
    Gateway(signs::Sign, Vec<(String, String)>),
    /// Whether to take this off a board.
    Unpost(signs::Sign, boards::Post),
    /// The last question of a trade, with the version whose content was shown.
    Final(u32),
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
    pub level: u32,
    pub world: String,
    pub role: &'static str,
    pub worlds: usize,
    /// In the same world, this player included.
    pub people: usize,
    pub own: Option<Own>,
    /// None without chat and friends.
    pub friend: Option<bool>,
    pub presence: Presence,
    pub trades: bool,
    /// Both wear a Battle Leash.
    pub duels: bool,
    /// The viewer may move this player in the world.
    pub manages: bool,
}
/// Only for the player's own profile.
pub(super) struct Own {
    pub credits: i32,
    /// Slots of the bag that are in use.
    pub kinds: usize,
    pub home: Option<String>,
    pub at: (i32, i32),
    pub standing: crate::gameplay::Standing,
    /// What meals and effects still do.
    pub meals: Vec<String>,
}

/// The buttons of the player menu, in the order of Wureta. Some features do not exist yet.
/// Their buttons are there all the same and say so.
const TILES: [(&str, &str, &str); 16] = [
    (
        "status",
        "Set Online Status",
        "interface/large/gui_wrench_online_status_1green.rttex",
    ),
    (
        "billboard",
        "Edit Billboard",
        "interface/large/gui_wrench_edit_billboard.rttex",
    ),
    (
        "wardrobe",
        "Wardrobe",
        "interface/large/gui_wrench_wardrobe.rttex",
    ),
    (
        "diary",
        "Seed Diary",
        "interface/large/gui_wrench_seed_diary.rttex",
    ),
    (
        "notebook",
        "Notebook",
        "interface/large/gui_wrench_notebook.rttex",
    ),
    (
        "goals",
        "Goals & Quests",
        "interface/large/gui_wrench_goals_quests.rttex",
    ),
    (
        "bonus",
        "Grow Pass",
        "interface/large/gui_wrench_daily_bonus_active.rttex",
    ),
    (
        "worlds",
        "My Worlds",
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
        "Marvelous Missions",
        "interface/large/gui_wrench_marvelous_missions.rttex",
    ),
    ("titles", "Title", "interface/large/gui_wrench_title.rttex"),
    (
        "market",
        "Trade-Scan",
        "interface/large/gui_wrench_trades.rttex",
    ),
    (
        "pets",
        "Battle Pets",
        "interface/large/gui_wrench_battle_pets.rttex",
    ),
    (
        "style",
        "Wrench Customization",
        "interface/large/gui_wrench_customization.rttex",
    ),
    (
        "bank",
        "World Lock Bank",
        "interface/large/gui_wrench_auction.rttex",
    ),
];
/// The label of a button of the player menu.
fn tile(action: &str) -> Option<&'static str> {
    TILES.iter().find(|t| t.0 == action).map(|t| t.1)
}

pub(super) fn item(raw: u32) -> ComfortResult<ItemId> {
    ItemId::new(raw.into()).ok_or_else(|| ComfortError::internal("item of a card"))
}

pub(super) fn card(id: &str, title: &str, icon: u32) -> ComfortResult<DialogBuilder> {
    Ok(Dialog::new(id)
        .title(RichText::default().colored(title, TextColor::White))
        .icon(item(icon)?)
        .theme(DialogTheme::CLIENT))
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
    let tiles = |d: DialogBuilder| {
        TILES.iter().fold(d, |d, (action, label, image)| {
            let image = match (*action, p.presence) {
                ("status", Presence::Busy) => "interface/large/gui_wrench_online_status_3red.rttex",
                ("status", Presence::Away) => {
                    "interface/large/gui_wrench_online_status_2yellow.rttex"
                }
                _ => image,
            };
            d.push_button(act(action, label, Tone::Unset).picture(image))
        })
    };
    let white = |text: String| (text, TextColor::White);
    let line = |parts: Vec<(String, TextColor)>| {
        parts
            .into_iter()
            .fold(RichText::default(), |line, (text, color)| {
                line.colored(text, color)
            })
    };
    let gray = |text: &str| (text.to_owned(), TextColor::Gray);
    let people = if p.people == 1 { "person" } else { "people" };
    let hours = own.standing.seconds as f64 / 3600.;
    let title = RichText::default().colored(&p.name, TextColor::White);
    card("card.profile", &p.name, FIST)?
        .standing(
            title,
            own.standing.level,
            own.standing.experience,
            own.standing.needed(),
        )
        .row(tiles)
        .each(&own.meals, |d, meal| d.text(meal.clone()))
        .text(line(vec![
            gray("You have "),
            white(ledger::SLOTS.to_string()),
            gray(" backpack slots, "),
            white(own.kinds.to_string()),
            gray(" in use."),
        ]))
        .text(line(vec![
            gray("Current world: "),
            white(p.world.clone()),
            gray(" ("),
            white(x.to_string()),
            gray(", "),
            white(y.to_string()),
            gray(") ("),
            white(p.people.to_string()),
            gray(&format!(" {people}). You are {} here.", p.role)),
        ]))
        .when(own.home.is_some(), |d| {
            let home = own.home.clone().unwrap_or_default();
            d.text(line(vec![gray("Home World: "), white(home)]))
        })
        .text(line(vec![
            gray("You have "),
            (format!("{} gems", own.credits), TextColor::Yellow),
            gray(" and own "),
            white(p.worlds.to_string()),
            gray(" worlds."),
        ]))
        .text(line(vec![
            gray("Total time played is "),
            white(format!("{hours:.2}")),
            gray(" hours."),
        ]))
        .spacer()
        .close_button("Continue")
        .build()
}

/// Somebody else, with the buttons and the order of the original game.
fn other_menu(p: &Person) -> ComfortResult<Dialog> {
    let plain = |d: DialogBuilder, action: &str, label: &str| {
        d.push_button(act(action, label, Tone::Plain))
    };
    let title = RichText::default()
        .colored(&p.name, TextColor::White)
        .colored(" (", TextColor::SoftWhite)
        .colored(p.level.to_string(), TextColor::Green)
        .colored(")", TextColor::SoftWhite);
    card("card.profile", &p.name, FIST)?
        .title(title)
        .when(p.presence != Presence::Online, |d| {
            d.text(row("Status", p.presence.name(), TextColor::Yellow))
        })
        .when(p.trades, |d| plain(d, "trade", "Trade"))
        .when(p.friend.is_some(), |d| plain(d, "message", "Send Message"))
        .when(p.duels, |d| plain(d, "petbattle", "Pet Battle"))
        .when(p.manages, |d| {
            let d = d.push_button(act("kick", "Kick", Tone::Danger));
            plain(d, "pull", "Pull").push_button(act("worldban", "World Ban", Tone::Danger))
        })
        .when(p.friend == Some(false), |d| {
            plain(d, "friend", "Add as friend")
        })
        .when(p.friend == Some(true), |d| {
            plain(d, "unfriend", "Remove as friend")
        })
        .when(p.friend.is_some(), |d| {
            let d = plain(d, "ignore", "Ignore Player");
            plain(d, "report", "Report Player")
        })
        .spacer()
        .close_button("Continue")
        .build()
}

/// A question how many, as the original asks it.
fn count(
    (id, action): (&str, &str),
    raw: u32,
    title: RichText,
    (ask, warning): (RichText, Option<RichText>),
    (first, least, most): (u32, i64, u32),
) -> ComfortResult<Dialog> {
    Dialog::new(id)
        .title(title)
        .icon(item(raw)?)
        .theme(DialogTheme::CLIENT)
        .text(ask)
        .number("count", "", first.into(), least, most.into())
        .each(warning, |d, t| d.text(t))
        .push_button(Button::new(action, "OK", ButtonKind::Submit).by_default())
        .close_button("Cancel")
        .build()
}
fn named(raw: u32) -> String {
    blocks::name(raw).unwrap_or("this".into()).into()
}
fn red(text: &str) -> RichText {
    RichText::default().colored(text, TextColor::Red)
}

fn amount(raw: u32, most: u32) -> ComfortResult<Dialog> {
    let green = |text: &str| RichText::default().colored(text, TextColor::Green);
    let title = green("Trade")
        .text(" ")
        .colored(named(raw), TextColor::White);
    let ask = (green("Trade how many?"), None);
    count(("card.amount", "give"), raw, title, ask, (most, 1, most))
}

/// How much of an item leaves the bag.
fn part(raw: u32, most: u32, trash: bool) -> ComfortResult<Dialog> {
    let of = ("card.part", "part");
    if trash {
        let title = red("Trash").text(" ").colored(named(raw), TextColor::White);
        let ask = RichText::new("How many to ").colored("destroy", TextColor::Red);
        let ask = ask.text(format!("? (you have {most})"));
        return count(of, raw, title, (ask, None), (0, 0, most));
    }
    let title = RichText::default().colored(named(raw), TextColor::White);
    let warning = RichText::new(
        "If you are trying to trade an item with another player, use your wrench on them \
         instead to use our Trade System! ",
    );
    let warning = warning.colored("Dropping items is not safe!", TextColor::Red);
    let ask = ("How many to drop?".into(), Some(warning));
    count(of, raw, title, ask, (most, 1, most))
}

/// The last question before anything moves.
fn last(deal: &DealView) -> ComfortResult<Dialog> {
    let side = |d: DialogBuilder, bundle| -> ComfortResult<DialogBuilder> {
        let all = contents(bundle);
        let d = d.when(all.is_empty(), |d| d.text(red("Nothing!")));
        all.into_iter().try_fold(d, |d, (icon, text)| {
            let (n, what) = text.split_once(' ').unwrap_or(("", &text));
            let text = RichText::new("(").colored(n, TextColor::White);
            Ok(d.entry(item(icon)?, text.text(format!(") {what}"))))
        })
    };
    let d = card("card.final", "Trade Confirmation", menus::PORTAL)?
        .text(red("You'll give:"))
        .spacer();
    let d = side(d, &deal.mine)?
        .spacer()
        .text(RichText::default().colored("You'll get:", TextColor::Green))
        .spacer();
    side(d, &deal.theirs)?
        .spacer()
        .when(deal.theirs.is_empty(), |d| {
            d.text(red("SCAM WARNING: ").text(
                "You are about to do a trade without receiving anything in return. Once you do \
                 the trade you cannot get the items back.",
            ))
            .text(red("Do you really want to do this?"))
            .spacer()
        })
        .push_button(act("confirm", "Do The Trade!", Tone::Primary))
        .close_button("Cancel")
        .build()
}

impl Connections {
    fn card_session(&self, slot: usize) -> Option<SessionId> {
        self.peers[slot]?.session().ok()
    }

    /// Shows a card on the screen of a player, also without a request from them.
    pub(super) fn show_card(&mut self, slot: usize, dialog: ComfortResult<Dialog>, view: View) {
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
        let account = self.writers[slot]?;
        Some(Own {
            credits: self.shops[slot].credits,
            kinds: bag.slots().iter().flatten().count(),
            standing: {
                let mut standing = self.hub.standings.of(account);
                standing.seconds += self.since[slot].map_or(0, |s| s.elapsed().as_secs());
                standing
            },
            meals: {
                let now = ledger::now_ms();
                let meals = self.hub.meals.get(&account).copied().unwrap_or_default();
                let effects = self.hub.effects.get(&account);
                let mut lines = meals.lines(now);
                lines.extend(effects.into_iter().flat_map(|e| e.lines(now)));
                lines
            },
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
            level: self.level_of(target),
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
            presence: self.personas[target].presence,
            trades: self.hub.features.market,
            duels: !myself && self.wears_leash(slot) && self.wears_leash(target),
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
    /// Shows a page to a player who did not ask for it. Trades are not covered up.
    pub(super) fn show_offer(&mut self, slot: usize, sheet: ComfortResult<menus::Sheet>) {
        let busy = self.card_session(slot).and_then(|s| self.view(s));
        let trades = matches!(busy, Some(View::Amount(_) | View::Final(_)));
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

    pub(super) fn ask_amount(&mut self, slot: usize, raw: u32, most: u32) -> ComfortResult<()> {
        self.show_card(slot, amount(raw, most), View::Amount(raw));
        Ok(())
    }
    pub(super) fn ask_to_part(&mut self, slot: usize, raw: u32, held: u32, trash: bool) {
        self.show_card(slot, part(raw, held, trash), View::Part { raw, trash });
    }
    pub(super) fn show_last(&mut self, slot: usize, account: AccountId) {
        if let Some(deal) = self.deal_of(account) {
            self.show_card(slot, last(&deal), View::Final(deal.version));
        }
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
        let shown = self.view(session);
        response.fields.retain(|key, _| asked.contains(key));
        crate::dialogs::complete_pick(dialog, &mut response);
        let answer = self
            .cards
            .sessions
            .respond(session, &response, now, |_| false);
        if let Err(ref rejected) = answer {
            // The same clock as everywhere else in the guard.
            let clock = ledger::now_ms();
            let _ = self.hub.guard.check_dialog(account, rejected, clock);
            self.hub.guard.watch(account, clock);
        }
        let sent = match answer {
            Ok(Outcome::Submitted(sent)) => sent,
            Err(Rejection::Invalid(_)) => {
                self.push_card(slot, session);
                return nothing();
            }
            // Whoever closes the last question does not want the trade.
            Ok(Outcome::Closed) if matches!(shown, Some(View::Final(_))) => {
                let line = "/trade cancel";
                return Some(self.typed(store, state, slot, account, line, now).await);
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
        if matches!(view, View::Profile(_)) && sent.action == "diary" && self.ledger.sells_blocks()
        {
            return Some(Ok(self.open_diary(slot, account)));
        }
        if let (View::Profile(name), action) = (&view, sent.action.as_str()) {
            let place = match action {
                "message" => Some(Place::Message(name.clone())),
                "report" => Some(Place::Report(name.clone())),
                "worlds" => Some(Place::Worlds(0)),
                "status" => Some(Place::Status),
                "titles" => Some(Place::Titles),
                "missions" => Some(Place::Missions),
                "achievements" => Some(Place::Achievements),
                "notebook" => Some(Place::Notebook(0)),
                "pets" if self.ledger.sells_blocks() => Some(Place::Pets(pets::Page::Team)),
                "petbattle" => Some(Place::Pets(pets::Page::Duel(name.clone()))),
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
        if let View::Part { raw, trash } = view {
            let count = sent.values.number("count").unwrap_or(0);
            let count = u32::try_from(count).unwrap_or(0);
            if count == 0 {
                return nothing();
            }
            let done = self.part(state, slot, account, (raw, count), trash).await;
            return match done {
                Ok(()) => nothing(),
                Err(e) if matches!(e.kind(), ErrorKind::Storage | ErrorKind::Internal) => {
                    Some(Err(e))
                }
                Err(e) => Some(Ok(crate::logon::overlay(e.message()).into())),
            };
        }
        let door = match &view {
            View::Password(place) => Some((place.clone(), None)),
            View::Gateway(place, ways) => Some((place.clone(), Some(ways.clone()))),
            _ => None,
        };
        if let Some(door) = door {
            let pressed = (sent.action.as_str(), &sent.values);
            let went = self.answer_door(store, state, slot, account, door, pressed);
            return Some(match went.await {
                Err(e) if !matches!(e.kind(), ErrorKind::Storage | ErrorKind::Internal) => {
                    Ok(crate::logon::overlay(e.message()).into())
                }
                went => went,
            });
        }
        let written = match &view {
            View::Sign(sign) => {
                let words = match signs::Words::answered(sign.raw, &sent.values)? {
                    Ok(words) => words,
                    Err(e) => return Some(Ok(crate::logon::overlay(e.message()).into())),
                };
                let done = self.write(state, slot, account, sign.clone(), &words);
                Some(done.await)
            }
            View::Board(place, board) => {
                let shown = (place.clone(), board.clone());
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_board(state, slot, account, shown, pressed);
                Some(done.await)
            }
            View::Case(place, case) => {
                let shown = (place.clone(), case.clone());
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_case(state, slot, account, shown, pressed);
                Some(done.await)
            }
            View::Gift(place, raw) => {
                let gift = (place.clone(), *raw);
                let done = self.answer_gift(state, slot, account, gift, &sent.values);
                Some(done.await)
            }
            View::Vend(place, vend) => {
                let shown = (place.clone(), vend.clone());
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_vend(state, slot, account, shown, pressed);
                Some(done.await)
            }
            View::Filling(place, raw) => {
                let count = sent.values.number("count").unwrap_or(0);
                let act = vending::Act::Stock(*raw, u32::try_from(count).unwrap_or(0));
                let done = self.change_vend(state, slot, account, place.clone(), act);
                Some(done.await)
            }
            View::Paying(place, offer, packs) => {
                let act = vending::Act::Buy(*offer, *packs, self.name_of(slot), now);
                let done = self.change_vend(state, slot, account, place.clone(), act);
                let done = done.await;
                if done.is_err() {
                    // Whoever saw an old offer sees the one of now, and can press again.
                    self.offer_again(state, slot, place, *offer).await;
                }
                Some(done)
            }
            View::Locker(place, find, at) => {
                let shown = (place.clone(), find.clone(), *at);
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_locker(state, slot, account, shown, pressed);
                Some(done.await)
            }
            View::Storing(place, raw) | View::Taking(place, raw) => {
                let count = sent.values.number("count").unwrap_or(0);
                let count = u32::try_from(count).unwrap_or(0);
                let act = match view {
                    View::Taking(..) => lockers::Act::Take(*raw, count),
                    _ => lockers::Act::Put(*raw, count),
                };
                let done = self.change_locker(state, slot, account, place.clone(), act);
                Some(done.await)
            }
            View::Oven(place) => {
                let pressed = (sent.action.as_str(), &sent.values);
                Some(self.answer_oven(slot, place.clone(), pressed).await)
            }
            View::Sewing(place, page) => {
                let shown = (place.clone(), *page);
                let pressed = (sent.action.as_str(), &sent.values);
                Some(self.answer_sewing(slot, shown, pressed).await)
            }
            View::Mixer(place, page) => {
                let shown = (place.clone(), *page);
                Some(self.answer_mixer(slot, account, shown, &sent.action).await)
            }
            View::Anvil(place) => {
                let act = forging::Act::Make(forging::chosen(&sent.action)?);
                Some(self.forge(state, slot, account, place.clone(), act).await)
            }
            View::Worm(place) if sent.action == "write" => {
                let done = self.answer_worm(state, slot, account, place.clone(), &sent.values);
                Some(done.await)
            }
            View::Cage(place) => {
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_cage(state, slot, account, place.clone(), pressed);
                Some(done.await)
            }
            View::Caging(place, raw) => {
                let act = match *raw {
                    pets::RESEQUENCER => pets::Act::Turn,
                    raw => pets::Act::Put(raw),
                };
                let done = self.change_cage(state, slot, account, place.clone(), act);
                Some(done.await)
            }
            View::Freeing(place) => {
                let act = pets::Act::Free;
                let done = self.change_cage(state, slot, account, place.clone(), act);
                Some(done.await)
            }
            View::Synth(place) => {
                let act = match sent.action.as_str() {
                    "start" => synth::Act::Start,
                    "stop" => synth::Act::Stop,
                    _ => return None,
                };
                Some(
                    self.synthesize(state, slot, account, place.clone(), act)
                        .await,
                )
            }
            View::Stitch(place, raw) => {
                let stitch = sewing::chosen(&sent.action)?;
                let act = sewing::Act::Add(*raw, Some(stitch));
                Some(self.sew(state, slot, account, place.clone(), act).await)
            }
            View::Heat(place, raw) => {
                let heat = sent.action.strip_prefix("heat.");
                let act = kitchen::Act::Add(*raw, heat.and_then(|h| h.parse().ok()));
                Some(self.cook(state, slot, account, place.clone(), act).await)
            }
            View::Lock(place, area, present) => {
                let shown = (place.clone(), area.clone(), present.clone());
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_lock(state, slot, account, shown, pressed);
                Some(done.await)
            }
            View::Dice(place) => {
                let pressed = (sent.action.as_str(), &sent.values);
                let done = self.answer_dice(state, slot, account, place.clone(), pressed);
                Some(done.await)
            }
            View::Unpost(place, post) => {
                let act = boards::Act::Remove(post.clone());
                let done = self.change_board(state, slot, account, place.clone(), act);
                Some(done.await)
            }
            _ => None,
        };
        if let Some(written) = written {
            return match written {
                Ok(()) => nothing(),
                Err(e) if matches!(e.kind(), ErrorKind::Storage | ErrorKind::Internal) => {
                    Some(Err(e))
                }
                Err(e) if e.kind() == ErrorKind::Forbidden => {
                    let text = "You may not change this.";
                    Some(Ok(crate::logon::overlay(text).into()))
                }
                Err(e) => Some(Ok(crate::logon::overlay(e.message()).into())),
            };
        }
        let line = match (&view, sent.action.as_str()) {
            (View::Profile(name), "pull") => format!("/pull {name}"),
            (View::Profile(name), "kick") => format!("/kick {name}"),
            (View::Profile(name), "worldban") => format!("/world ban {name}"),
            (View::Profile(name), "ignore") => format!("/ignore {name}"),
            (View::Profile(name), "friend") => format!("/friend {name}"),
            (View::Profile(name), "unfriend") => format!("/unfriend {name}"),
            (View::Profile(name), "trade") => {
                format!("/trade with {name}")
            }
            (View::Amount(raw), "give") => {
                let count = sent.values.number("count").unwrap_or(0);
                let count = u32::try_from(count).unwrap_or(0);
                if let Err(error) = self.put(state, account, *raw, count) {
                    self.hub
                        .push(1 << slot, crate::logon::overlay(error.message()));
                }
                return nothing();
            }
            (View::Final(version), "confirm") => format!("/trade accept {version}"),
            _ => return nothing(),
        };
        Some(self.typed(store, state, slot, account, &line, now).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(dialog: ComfortResult<Dialog>) -> String {
        NativeRenderer.render(&dialog.unwrap(), "kd_1").unwrap()
    }
    fn person(own: bool, friend: Option<bool>) -> Person {
        Person {
            name: "Bravo".into(),
            level: 7,
            world: "HARBOR".into(),
            role: "builder",
            worlds: 2,
            people: 1,
            own: own.then_some(Own {
                credits: 85,
                kinds: 4,
                home: None,
                at: (3, 4),
                standing: Default::default(),
                meals: vec![],
            }),
            friend,
            presence: Presence::Online,
            trades: true,
            duels: false,
            manages: false,
        }
    }

    #[test]
    fn profiles_of_others_hide_bag_and_balance() {
        let own = drawn(profile(&person(true, Some(false))));
        for shown in ["add_player_info|`wBravo``|1|0|150|", "85 gems", "0.00"] {
            assert!(own.contains(shown), "{shown}: {own}");
        }
        assert!(!own.contains("|trade|") && !own.contains("|friend|"));
        // They are behind a button that clients have themselves.
        assert!(!own.contains("Friends"));
        let other = drawn(profile(&person(false, Some(false))));
        // Every tile is a picture in one row and has a page behind it.
        for (action, label, image) in TILES {
            let button = format!("add_custom_button|{action}|image:{image};image_size:400,260;");
            assert!(own.contains(&button), "{button}: {own}");
            assert_eq!(tile(action), Some(label));
            assert!(drawn(menus::later(label).unwrap().finish().map(|p| p.0)).contains("|back|"));
        }
        for hidden in [
            "backpack",
            "Home",
            "gems",
            "Friends",
            "Current world",
            "add_player_info",
        ] {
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
    fn the_last_question_names_everything_and_warns_of_gifts() {
        let mut deal = DealView {
            mine: ledger::Ledger::parcel(40, 0, 0),
            theirs: ledger::Ledger::parcel(0, 12, 5),
            version: 3,
        };
        let shown = drawn(last(&deal));
        for text in [
            "(`w40``) Dirt",
            "(`w12``) Rock",
            "(`w5``) gems",
            "|confirm|",
        ] {
            assert!(shown.contains(text), "{text}: {shown}");
        }
        assert!(!shown.contains("SCAM"));
        deal.theirs = Default::default();
        let shown = drawn(last(&deal));
        assert!(shown.contains("SCAM WARNING") && shown.contains("Nothing!"));
    }

    #[test]
    fn nobody_can_offer_more_than_they_have() {
        let form = amount(2, 7).unwrap();
        let mut sessions = DialogSessions::new(TTL_MS);
        let session = SessionId::new(1).unwrap();
        for (typed, allowed) in [("7", true), ("8", false), ("0", false), ("x", false)] {
            sessions.open(session, form.clone(), View::Amount(2), 0);
            let token = sessions.current(session).unwrap().1.to_owned();
            let packet = format!(
                "action|dialog_return\ndialog_name|{token}\nbuttonClicked|give\ncount|{typed}"
            );
            let answer = sessions.respond(session, &parse_response(&packet).unwrap(), 1, |_| false);
            let sent = matches!(answer, Ok(Outcome::Submitted(_)));
            assert_eq!(sent, allowed, "{typed}");
        }
    }
}
