//! Pages of Kelp UI that players reach from their profile and by commands. A page shows what the server knows. Its
//! buttons open another page or type a command, so all rules stay with the commands.
use super::cards::{act, card, View, DOOR, FIST, WRENCH};
use super::hub::Ask;
use super::ledger::market::{Auctioned, Offered};
use super::ledger::vending::Found;
use super::persona::Wish;
use super::questions::Names;
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, DialogBuilder, Input, NoticeKind, Tone, Values};
use crate::permissions::{Access, AccessChange, AccessList, WorldAction};
use crate::players::Presence;
use crate::social::GroupKind;
use crate::text::{RichText, TextColor, TextRules};
use crate::worlds::Policy;
use std::collections::BTreeMap;

/// The picture of everything about friends.
pub(super) const PORTAL: u32 = 1366;
/// Rows on one page of a list.
const ROWS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    Commands(Vec<String>),
    People(usize),
    /// Behind the button for friends that clients have.
    Portal,
    /// Friends who are here.
    Friends(usize),
    /// All of them.
    Everyone(usize),
    /// Adds and removes friends by name.
    EditFriends,
    /// A part of the portal that Kelp does not have yet.
    Missing(&'static str),
    /// What a player has traded.
    Trades,
    Ignored(usize),
    Contact(AccountId),
    /// Text for a player with this name.
    Message(String),
    Report(String),
    Worlds(usize),
    /// Words to look for, a page, and what to buy first.
    Items(String, usize, Option<u16>),
    /// A page, and what to put on or take off first.
    Wardrobe(usize, Option<u16>),
    /// About oneself, see `persona`.
    Status,
    Titles,
    Missions,
    Achievements,
    /// A page of all kinds of things a player ever had.
    Collection(usize),
    /// The calendar, and one event of it.
    Events(usize),
    Event(u64),
    /// Search words and a page of the splice discovery journal.
    Diary(String, usize),
    /// Letters, see `mail`. A page of the list, one letter, and who gets the next.
    Mail(usize),
    Letter(u64),
    WritingTo(String),
    /// Something for this friend out of a page of the bag, and which item it is.
    Picking(String, usize),
    Packing(String, u32),
    /// Only gems for this friend.
    Gemming(String),
    /// Guilds, see `guilds`.
    Guild,
    Guilds(usize),
    GuildCreate,
    GuildInvites(usize),
    GuildMembers(usize),
    GuildMember(AccountId),
    GuildTransfer,
    GuildLeave,
    GuildVault(usize),
    GuildVaultPick(usize),
    GuildVaultPut(u32),
    GuildVaultTake(u32),
    GuildVaultLog(usize),
    GuildContributions(usize),
    GuildContribPick(usize),
    GuildContribPut(u32),
    GuildLeaderboard(Option<u64>, usize),
    Notebook(usize),
    Writing(usize),
    World,
    Settings,
    Members(usize),
    Member(AccountId),
    Rights(AccountId),
    Log(usize),
    Give,
    /// A world somebody offers, and their name.
    Offered(WorldId, String),
    Market,
    Auctions(usize),
    Auction(String),
    /// What to sell, then how.
    NewAuction(usize),
    AuctionOf(u32),
    Offers(usize),
    Offer(String),
    NewOffer(usize),
    OfferOf(u32),
    /// DigiVends that sell something with these words, and a page.
    Shops(String, usize),
    /// The market for fish, and whether to sell all of them.
    Fish(bool),
    /// Battle pets, see `pets`.
    Pets(super::pets::Page),
    Reports(usize),
    Favorites,
    Outfits,
    /// What restricts the player now, and one form to appeal.
    Restrictions,
    Appeal(u64),
    /// The same appeal for an operator.
    Plea(u64),
    Case(u64),
}

/// What a button does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Go(Place),
    /// A command. Names in braces are fields of the page.
    Type(String),
    /// Keeps the field `note` as this page of the notebook. It may be longer than a command.
    Note(usize),
}
pub(super) type Steps = BTreeMap<String, Step>;

/// Puts fields into a command. What a player typed is never searched for braces.
pub(super) fn filled(command: &str, values: &Values) -> String {
    let mut out = String::new();
    let mut rest = command;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, tail) = after.split_once('}').unwrap_or((after, ""));
        out.push_str(before);
        match (values.number(name), values.text(name)) {
            (Ok(n), _) => out.push_str(&n.to_string()),
            (_, Ok(text)) => out.push_str(text.trim()),
            _ => {}
        }
        rest = tail;
    }
    out + rest
}

/// A dialog together with what its buttons do.
pub(super) struct Sheet {
    dialog: DialogBuilder,
    steps: Steps,
    /// On the button of the client below the page.
    end: &'static str,
}

impl Sheet {
    pub(super) fn new(id: &str, title: &str, icon: u32) -> ComfortResult<Self> {
        Ok(Self {
            dialog: card(&format!("menu.{id}"), title, icon)?,
            steps: Steps::new(),
            end: "Close",
        })
    }
    pub(super) fn with(mut self, change: impl FnOnce(DialogBuilder) -> DialogBuilder) -> Self {
        self.dialog = change(self.dialog);
        self
    }
    pub(super) fn text(self, text: impl Into<RichText>) -> Self {
        self.with(|d| d.text(text))
    }
    pub(super) fn ends(mut self, label: &'static str) -> Self {
        self.end = label;
        self
    }
    pub(super) fn space(self) -> Self {
        self.with(DialogBuilder::spacer)
    }
    pub(super) fn when(self, condition: bool, change: impl FnOnce(Self) -> Self) -> Self {
        match condition {
            true => change(self),
            false => self,
        }
    }
    pub(super) fn button(mut self, key: &str, label: &str, tone: Tone, step: Step) -> Self {
        self.steps.insert(key.into(), step);
        self.with(|d| d.push_button(act(key, label, tone)))
    }
    pub(super) fn go(self, key: &str, label: &str, to: Place) -> Self {
        self.button(key, label, Tone::Plain, Step::Go(to))
    }
    pub(super) fn types(self, key: &str, label: &str, tone: Tone, line: impl Into<String>) -> Self {
        self.button(key, label, tone, Step::Type(line.into()))
    }
    /// A command with fields, which are checked first.
    pub(super) fn submit(
        mut self,
        key: &str,
        label: &str,
        tone: Tone,
        line: impl Into<String>,
    ) -> Self {
        self.steps.insert(key.into(), Step::Type(line.into()));
        self.with(|d| d.push_button(Button::new(key, label, ButtonKind::Submit).tone(tone)))
    }
    pub(super) fn keeps_note(mut self, key: &str, label: &str, page: usize) -> Self {
        self.steps.insert(key.into(), Step::Note(page));
        self.with(|d| {
            d.push_button(Button::new(key, label, ButtonKind::Submit).tone(Tone::Primary))
        })
    }
    pub(super) fn write(self, name: &str, label: &str, least: u16, most: u16) -> Self {
        self.with(|d| d.field(Input::text(name, label, TextRules::line(least, most))))
    }
    fn number(self, name: &str, label: &str, value: i64, most: i64) -> Self {
        self.with(|d| d.number(name, label, value.min(most), 1, most))
    }
    pub(super) fn count(self, name: &str, label: &str, value: i64, most: i64) -> Self {
        self.with(|d| d.number(name, label, value, 0, most.max(value)))
    }
    /// One page of a list. Only its own rows are asked for, because names cost a lookup.
    pub(super) fn rows<T>(
        mut self,
        all: &[T],
        page: usize,
        to: impl Fn(usize) -> Place,
        row: impl Fn(&T) -> (String, Option<Step>),
    ) -> Self {
        let pages = all.len().div_ceil(ROWS).max(1);
        let page = page.min(pages - 1);
        for (n, one) in all.iter().skip(page * ROWS).take(ROWS).enumerate() {
            self = match row(one) {
                (label, Some(step)) => self.button(&format!("row.{n}"), &label, Tone::Plain, step),
                (label, None) => self.text(label),
            };
        }
        self.when(pages > 1, |s| {
            s.space()
                .text(format!("Page {} of {pages}", page + 1))
                .when(page + 1 < pages, |s| {
                    s.go("next", "Next page", to(page + 1))
                })
                .when(page > 0, |s| {
                    s.go("previous", "Previous page", to(page - 1))
                })
        })
    }
    pub(super) fn back(self, to: Place) -> Self {
        self.space().go("back", "Back", to)
    }
    /// The way back from the first page of a feature.
    pub(super) fn back_to_profile(self) -> Self {
        self.space().types("back", "Back", Tone::Plain, "/profile")
    }
    pub(super) fn finish(self) -> ComfortResult<(Dialog, View)> {
        let dialog = self.dialog.close_button(self.end).build()?;
        Ok((dialog, View::Menu(self.steps)))
    }
}

/// Decides which buttons are worth showing. The commands check again.
pub(super) struct Sight {
    pub items: bool,
    pub social: bool,
    pub market: bool,
}

/// For a button of the player menu whose feature does not exist yet.
pub(super) fn later(label: &str) -> ComfortResult<Sheet> {
    Ok(missing(label)?.back_to_profile())
}
fn missing(label: &str) -> ComfortResult<Sheet> {
    Ok(Sheet::new("later", label, WRENCH)?
        .text("This part of the original game has not been brought to Kelp yet.")
        .text("Nothing is lost. The button starts to work once it is here."))
}

fn commands(lines: &[String]) -> ComfortResult<Sheet> {
    let s = Sheet::new("commands", "Commands", WRENCH)?;
    let s = lines.iter().fold(s, |s, line| s.text(line.as_str()));
    Ok(s.back_to_profile())
}

fn message(name: &str) -> ComfortResult<Sheet> {
    Ok(Sheet::new("message", &format!("Message to {name}"), FIST)?
        .text("Only this player reads it.")
        .write("text", "Message", 1, 120)
        .submit(
            "send",
            "Send",
            Tone::Primary,
            format!("/msg {name} {{text}}"),
        )
        .back(Place::Friends(0)))
}

fn report(name: &str) -> ComfortResult<Sheet> {
    Ok(Sheet::new("report", &format!("Report {name}"), WRENCH)?
        .text("Say what happened and in which world. The operators read it.")
        .write("text", "What happened", 5, 200)
        .submit(
            "send",
            "Send report",
            Tone::Danger,
            format!("/report {name} {{text}}"),
        )
        .back(Place::People(0)))
}

fn worlds(rows: &[(&str, bool, usize)], here: &str, page: usize) -> ComfortResult<Sheet> {
    let s = Sheet::new("worlds", "Worlds", DOOR)?
        .write("world", "Name of a world", 1, 24)
        .submit("visit", "Go there", Tone::Primary, "/warp {world}")
        .go("favorites", "Favorite worlds", Place::Favorites)
        .space()
        .rows(rows, page, Place::Worlds, |&(name, mine, n)| {
            let own = if mine { ", yours" } else { "" };
            let line = format!("{name}, {n} inside{own}");
            match name == here {
                true => (format!("{line}, you are here"), None),
                false => (line, Some(Step::Type(format!("/warp {name}")))),
            }
        });
    Ok(s.back_to_profile())
}

fn world(
    world: &WorldId,
    owner: &str,
    land: &ledger::Land,
    viewer: AccountId,
) -> ComfortResult<Sheet> {
    let list = &land.access;
    let state = match list.public {
        Access::Build => "open for building by everyone",
        _ => "locked",
    };
    let manages = list.allows(viewer, WorldAction::ManageAccess);
    let settings = list.allows(viewer, WorldAction::ManageSettings);
    let shown = match land.settings.listed {
        true => "listed in the menu",
        false => "not listed",
    };
    let s = Sheet::new("world", world.as_str(), DOOR)?
        .text(format!("{world} belongs to {owner}, {state}"))
        .text(format!("Your role: {}", list.level(viewer).role()))
        .when(manages, |s| {
            s.text(format!(
                "Up to {} players, {shown}",
                land.settings.max_players
            ))
            .space()
            .go("members", "Members", Place::Members(0))
            .go("log", "Latest changes", Place::Log(0))
        })
        .when(manages || settings, |s| {
            s.go("settings", "Settings", Place::Settings)
        })
        .when(list.owner() == Some(viewer), |s| {
            s.go("give", "Give this world away", Place::Give)
        });
    Ok(s.back_to_profile())
}

fn settings(land: &ledger::Land, viewer: AccountId) -> ComfortResult<Sheet> {
    let list = &land.access;
    let open = list.public == Access::Build;
    let s = Sheet::new("settings", "World settings", WRENCH)?
        .when(
            list.allows(viewer, WorldAction::ManageAccess),
            |s| match open {
                true => s.text("Everyone may build here.").types(
                    "lock",
                    "Only members build",
                    Tone::Primary,
                    "/world lock",
                ),
                false => s.text("Only members build here.").types(
                    "open",
                    "Let everyone build",
                    Tone::Danger,
                    "/world open",
                ),
            },
        )
        .when(list.allows(viewer, WorldAction::ManageSettings), |s| {
            let s = s.space();
            let s = match land.settings.listed {
                true => s.text("Everyone sees this world in the menu.").types(
                    "hide",
                    "Hide it",
                    Tone::Plain,
                    "/world hide",
                ),
                false => s.text("Only you see this world in the menu.").types(
                    "show",
                    "Show it to everyone",
                    Tone::Plain,
                    "/world show",
                ),
            };
            let most = LIMIT as i64;
            let now = i64::from(land.settings.max_players);
            s.space()
                .number("players", "Most players at a time", now, most)
                .submit("limit", "Save limit", Tone::Plain, "/world limit {players}")
        });
    Ok(s.back(Place::World))
}

fn members(list: &AccessList, names: &Names, page: usize) -> ComfortResult<Sheet> {
    let all: Vec<_> = list.members().collect();
    let s = Sheet::new("members", "Members", FIST)?
        .when(all.is_empty(), |s| s.text("Nobody but the owner yet."))
        .rows(&all, page, Place::Members, |(id, level)| {
            let label = format!("{}: {}", names.show(*id), level.role());
            (label, Some(Step::Go(Place::Member(*id))))
        })
        .space()
        .write("player", "Name of a player", 3, 20)
        .submit(
            "builder",
            "Add as builder",
            Tone::Primary,
            "/world role {player} builder",
        )
        .submit(
            "visitor",
            "Add as visitor",
            Tone::Plain,
            "/world role {player} visitor",
        )
        .submit(
            "ban",
            "Ban from this world",
            Tone::Danger,
            "/world ban {player}",
        );
    Ok(s.back(Place::World))
}

fn member(list: &AccessList, id: AccountId, name: &str, viewer: AccountId) -> ComfortResult<Sheet> {
    let (level, mine) = (list.level(id), list.level(viewer));
    let banned = level == Access::None;
    let mut s = Sheet::new("member", name, FIST)?.text(format!("Role: {}", level.role()));
    if level >= mine {
        return Ok(s
            .text("Only somebody with a higher role can change this.")
            .back(Place::Members(0)));
    }
    s = s.space();
    for (to, role) in [
        (Access::Visit, "visitor"),
        (Access::Build, "builder"),
        (Access::Manage, "administrator"),
        (Access::CoOwner, "co-owner"),
    ] {
        // Nobody hands out their own role.
        if to != level && to < mine {
            let line = format!("/world role {name} {role}");
            s = s.types(role, &format!("Make {role}"), Tone::Plain, line);
        }
    }
    let (label, tone) = match banned {
        true => ("Lift the ban", Tone::Primary),
        false => ("Take off the list", Tone::Danger),
    };
    Ok(s.when(!banned, |s| {
        s.go("rights", "Single rights", Place::Rights(id))
    })
    .types("remove", label, tone, format!("/world remove {name}"))
    .when(!banned, |s| {
        s.types(
            "ban",
            "Ban from this world",
            Tone::Danger,
            format!("/world ban {name}"),
        )
    })
    .back(Place::Members(0)))
}

fn rights(list: &AccessList, id: AccountId, name: &str) -> ComfortResult<Sheet> {
    let mut s = Sheet::new("rights", &format!("Rights of {name}"), WRENCH)?
        .text("Press a right to change it. Changing the role does not reset them.");
    for action in WorldAction::ALL {
        if action == WorldAction::TransferOwnership {
            continue;
        }
        let right = action.name();
        let (now, next) = match list.allows(id, action) {
            true => ("yes", "deny"),
            false => ("no", "allow"),
        };
        let line = format!("/world {next} {name} {right}");
        s = s.types(right, &format!("{right}: {now}"), Tone::Plain, line);
    }
    Ok(s.back(Place::Member(id)))
}

/// One line for a stored change of rights.
fn changed(policy: &Policy, names: &Names) -> String {
    let name = |id: &AccountId| names.show(*id);
    match policy {
        Policy::Access(AccessChange::SetLevel { target, level }) => {
            format!("{} became {}", name(target), level.role())
        }
        Policy::Access(AccessChange::Remove { target }) => format!("{} was removed", name(target)),
        Policy::Access(AccessChange::SetRight {
            target,
            action,
            allowed,
        }) => {
            let how = match allowed {
                Some(true) => "allowed",
                Some(false) => "denied",
                None => "reset",
            };
            format!("{} {how} for {}", action.name(), name(target))
        }
        Policy::Access(AccessChange::SetPublic { level }) => match level {
            Access::Build => "opened for everyone".into(),
            _ => "locked".into(),
        },
        Policy::Access(AccessChange::Transfer { to }) => format!("given to {}", name(to)),
        Policy::Settings(_) => "settings changed".into(),
    }
}

fn log(land: &ledger::Land, names: &Names, page: usize) -> ComfortResult<Sheet> {
    let all: Vec<_> = land.audit.iter().rev().collect();
    Ok(Sheet::new("log", "World log", WRENCH)?
        .when(all.is_empty(), |s| s.text("No changes yet."))
        .rows(&all, page, Place::Log, |r| {
            let what = changed(&r.change, names);
            (
                format!("{}. {}: {what}", r.number, names.show(r.actor)),
                None,
            )
        })
        .back(Place::World))
}

fn give(world: &WorldId) -> ComfortResult<Sheet> {
    let warning = "You lose all rights here as soon as the other player accepts.";
    Ok(Sheet::new("give", &format!("Give {world} away"), DOOR)?
        .with(|d| d.notice(NoticeKind::Warning, warning))
        .text("The player must be in a world and has a minute to accept.")
        .write("player", "Name of the new owner", 3, 20)
        .submit(
            "offer",
            "Offer this world",
            Tone::Danger,
            "/world transfer {player}",
        )
        .back(Place::World))
}

fn offered(world: &WorldId, from: &str) -> ComfortResult<Sheet> {
    Ok(Sheet::new("offered", "A world for you", DOOR)?
        .text(format!("{from} wants to give you {world}."))
        .text("You have a minute to decide.")
        .space()
        .types("accept", "Take it", Tone::Primary, "/world accept"))
}

fn market(credits: i32) -> ComfortResult<Sheet> {
    Ok(Sheet::new("market", "Market", WRENCH)?
        .text(RichText::new("Gems  ").colored(credits.to_string(), TextColor::Yellow))
        .space()
        .go("offers", "Fixed prices", Place::Offers(0))
        .go("auctions", "Auctions", Place::Auctions(0))
        .go("shops", "DigiVends", Place::Shops(String::new(), 0))
        .space()
        .go("newoffer", "Sell at a fixed price", Place::NewOffer(0))
        .go("newauction", "Start an auction", Place::NewAuction(0))
        .types("claim", "Fetch waiting goods", Tone::Plain, "/claim")
        .back_to_profile())
}

fn shops(all: &[Found], here: &WorldId, find: &str, page: usize) -> ComfortResult<Sheet> {
    let pages = all.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let mut s = Sheet::new("shops", "DigiVends", super::vending::DIGIVEND)?.text(match all.len() {
        0 => "No DigiVend sells that now.".to_owned(),
        n => format!("{n} offers, the cheapest of each item first. Press one to go there."),
    });
    for (n, one) in all.iter().skip(page * ROWS).take(ROWS).enumerate() {
        let line = format!("{}, {} left, {}", one.offer.line(), one.stock, one.world);
        s = match one.world == *here {
            true => s.text(format!("{line}, you are here")),
            false => {
                let go = Step::Type(format!("/warp {}", one.world));
                s.button(&format!("row.{n}"), &line, Tone::Plain, go)
            }
        };
    }
    let to = |page| Place::Shops(find.to_owned(), page);
    Ok(s.space()
        .when(page + 1 < pages, |s| {
            s.go("next", "Next page", to(page + 1))
        })
        .when(page > 0, |s| {
            s.go("previous", "Previous page", to(page - 1))
        })
        .write("find", "Name of an item", 1, 30)
        .submit("search", "Search", Tone::Primary, "/shops {find}")
        .back(Place::Market))
}

fn auctions(all: &[Auctioned], page: usize) -> ComfortResult<Sheet> {
    Ok(Sheet::new("auctions", "Auctions", WRENCH)?
        .when(all.is_empty(), |s| s.text("No auctions are running."))
        .rows(all, page, Place::Auctions, |a| {
            (a.line(), Some(Step::Go(Place::Auction(a.id.clone()))))
        })
        .space()
        .go("new", "Start an auction", Place::NewAuction(0))
        .back(Place::Market))
}

fn auction(a: &Auctioned, credits: i32) -> ComfortResult<Sheet> {
    let id = &a.id;
    let (credits, least) = (i64::from(credits), a.next_bid as i64);
    let s = Sheet::new("auction", &format!("Auction {id}"), a.item.get() as u32)?
        .text(a.line())
        .text(format!("You have {credits} gems."))
        .space();
    let s = match (a.yours, a.leading) {
        (true, _) if a.bids => s.text("Somebody has bid, so this runs to its end."),
        (true, _) => {
            let line = format!("/auction cancel {id}");
            s.types("cancel", "Cancel this auction", Tone::Danger, line)
        }
        (_, true) => s.text("You lead. Your gems are set aside until somebody bids more."),
        _ if credits < least => {
            let missing = least - credits;
            s.text(format!("You need {missing} more gems to bid."))
        }
        _ => s
            .with(|d| d.number("gems", "Your bid", least, least, credits))
            .submit(
                "bid",
                "Bid",
                Tone::Primary,
                format!("/auction bid {id} {{gems}}"),
            ),
    };
    Ok(s.back(Place::Auctions(0)))
}

/// The first step of a sale: everything in the bag that can change hands.
fn goods(bag: &[(u32, u32)], page: usize, auction: bool) -> ComfortResult<Sheet> {
    let (key, title) = match auction {
        true => ("auctiongoods", "Start an auction"),
        false => ("offergoods", "Sell at a fixed price"),
    };
    let to = match auction {
        true => Place::NewAuction,
        false => Place::NewOffer,
    };
    let empty = "Your backpack has nothing to sell. Break a block, then come back.";
    Ok(Sheet::new(key, title, WRENCH)?
        .text("What do you want to sell?")
        .when(bag.is_empty(), |s| s.text(empty))
        .rows(bag, page, to, |(raw, count)| {
            let name = blocks::name(*raw).unwrap_or("item".into());
            let next = match auction {
                true => Place::AuctionOf(*raw),
                false => Place::OfferOf(*raw),
            };
            (format!("{name}, you have {count}"), Some(Step::Go(next)))
        })
        .back(Place::Market))
}
/// The second step. Both ways to sell ask for a number of things first.
fn selling(
    s: Sheet,
    (raw, held): (u32, u32),
    fields: impl FnOnce(Sheet) -> Sheet,
    line: &str,
) -> Sheet {
    let name = blocks::name(raw).unwrap_or("item".into());
    let s = s.text(format!("You have {held} {name}."));
    if held == 0 {
        return s.text("Pick something else from your backpack.");
    }
    let count = i64::from(held.min(200));
    fields(s.number("count", "How many together", 1, count)).submit(
        "sell",
        "Sell",
        Tone::Primary,
        line.replace("ITEM", &raw.to_string()),
    )
}
fn new_auction(raw: u32, held: u32) -> ComfortResult<Sheet> {
    let s = Sheet::new("newauction", "Start an auction", raw)?;
    let fields = |s: Sheet| {
        s.number("minimum", "First bid in gems", 10, 1_000_000)
            .number("hours", "Hours", 1, 24)
    };
    let line = "/auction sell ITEM {count} {minimum} {hours}h";
    Ok(selling(s, (raw, held), fields, line).back(Place::NewAuction(0)))
}
fn new_offer(raw: u32, held: u32) -> ComfortResult<Sheet> {
    let s = Sheet::new("newoffer", "Sell at a fixed price", raw)?;
    let fields = |s: Sheet| {
        s.number("price", "Price of one pack", 10, 1_000_000)
            .number("packs", "Number of packs", 1, 200)
    };
    let line = "/offer sell ITEM {count} {price} {packs}";
    Ok(selling(s, (raw, held), fields, line).back(Place::NewOffer(0)))
}

fn offers(all: &[Offered], page: usize) -> ComfortResult<Sheet> {
    Ok(Sheet::new("offers", "Offers", WRENCH)?
        .when(all.is_empty(), |s| s.text("Nothing is on offer."))
        .rows(all, page, Place::Offers, |o| {
            (o.line(), Some(Step::Go(Place::Offer(o.id.clone()))))
        })
        .space()
        .go("new", "Sell something", Place::NewOffer(0))
        .back(Place::Market))
}

fn offer(o: &Offered, credits: i32) -> ComfortResult<Sheet> {
    let id = &o.id;
    let credits = u64::try_from(credits).unwrap_or(0);
    let most = (credits / o.price.max(1)).min(o.packs).min(200);
    let s = Sheet::new("offer", &format!("Offer {id}"), o.item.get() as u32)?
        .text(o.line())
        .text(format!("You have {credits} gems."))
        .space();
    let s = if o.yours {
        s.number("price", "New price of one pack", o.price as i64, 1_000_000)
            .submit(
                "reprice",
                "Change price",
                Tone::Plain,
                format!("/offer price {id} {{price}}"),
            )
            .types(
                "close",
                "Take it back",
                Tone::Danger,
                format!("/offer close {id}"),
            )
    } else if o.packs == 0 {
        s.text("Sold out.")
    } else if most == 0 {
        s.text(format!("You need {} more gems.", o.price - credits))
    } else {
        let line = format!("/offer buy {id} {} {{packs}}", o.version);
        s.number("packs", "How many packs", 1, most as i64).submit(
            "buy",
            "Buy",
            Tone::Primary,
            line,
        )
    };
    Ok(s.back(Place::Offers(0)))
}

fn case(r: &crate::social::Report, from: &str, about: &str) -> ComfortResult<Sheet> {
    let line = |command: &str| format!("{command} {about} {{hours}}h {{reason}}");
    let (mute, trade) = (line("/sanction mute"), line("/sanction trade"));
    Ok(Sheet::new("case", &format!("Report {}", r.id), WRENCH)?
        .text(format!("{from} about {about}"))
        .text(r.text.as_str())
        .space()
        .types(
            "done",
            "Close report",
            Tone::Primary,
            format!("/close-report {}", r.id),
        )
        .space()
        .number("hours", "Hours", 1, 30 * 24)
        .write("reason", "Reason", 3, 120)
        .submit("mute", "Stop them from speaking", Tone::Danger, mute)
        .submit("trade", "Stop them from trading", Tone::Danger, trade)
        .submit("ban", "Ban the account", Tone::Danger, line("/tempban"))
        .back(Place::Reports(0)))
}

fn restriction(kind: crate::social::SanctionKind) -> &'static str {
    use crate::social::SanctionKind::*;
    match kind {
        Mute => "You may not speak",
        TradeRestriction => "You may not trade",
        Ban => "You may not enter",
    }
}
fn how_long(s: &crate::social::Sanction, now: u64) -> String {
    let left = |end: u64| {
        format!(
            "for {} more",
            crate::text::format::duration(end.saturating_sub(now))
        )
    };
    s.until.map_or("for good".into(), left)
}
fn restrictions(all: &[&crate::social::Sanction], now: u64) -> ComfortResult<Sheet> {
    let new = Sheet::new("restrictions", "Restrictions", WRENCH)?;
    let new = new.when(all.is_empty(), |s| s.text("Nothing restricts you."));
    let new = all.iter().fold(new, |s, one| {
        let line = format!(
            "{}. {} {}",
            one.id,
            restriction(one.kind),
            how_long(one, now)
        );
        let s = s.text(line).text(format!("Reason: {}", one.reason));
        match one.appeal.as_ref().map(|a| &a.decided) {
            None => s.go(
                &format!("appeal.{}", one.id),
                &format!("Appeal against {}", one.id),
                Place::Appeal(one.id),
            ),
            Some(None) => s.text("Your appeal waits for an operator."),
            Some(Some((_, _, why))) => s.text(format!("Your appeal was refused: {why}")),
        }
    });
    Ok(new.back_to_profile())
}
fn appeal(id: u64) -> ComfortResult<Sheet> {
    Ok(
        Sheet::new("appeal", &format!("Appeal against {id}"), WRENCH)?
            .text("Say why it should end. There is one appeal for each restriction.")
            .write("text", "Your words", 5, 200)
            .submit(
                "send",
                "Send appeal",
                Tone::Primary,
                format!("/appeal {id} {{text}}"),
            )
            .back(Place::Restrictions),
    )
}
fn plea(
    (s, a): (&crate::social::Sanction, &crate::social::Appeal),
    (who, by): (&str, &str),
    now: u64,
) -> ComfortResult<Sheet> {
    let line = |what: &str| format!("/decide {} {what} {{reason}}", s.id);
    Ok(
        Sheet::new("plea", &format!("Appeal against {}", s.id), WRENCH)?
            .text(format!(
                "{who} was told: {} {}",
                restriction(s.kind),
                how_long(s, now)
            ))
            .text(format!("Reason of {by}: {}", s.reason))
            .text(format!("{who} says: {}", a.text))
            .space()
            .write("reason", "Why you decide so", 3, 120)
            .submit("lift", "Lift the restriction", Tone::Primary, line("lift"))
            .submit("keep", "Keep it", Tone::Danger, line("keep"))
            .back(Place::Reports(0)),
    )
}

/// Pages that need nothing but what they are called with.
pub(super) fn plain(place: &Place) -> ComfortResult<Sheet> {
    match place {
        Place::Commands(lines) => commands(lines),
        Place::Offered(world, from) => offered(world, from),
        _ => Err(ComfortError::internal("page with content")),
    }
}

impl Connections {
    /// What is in the bag, except for the tools that nobody can lose.
    pub(super) fn for_sale(&self, state: &EngineState, slot: usize) -> Vec<(u32, u32)> {
        let actor = self.here(state, slot);
        let Some(actor) = actor.and_then(|(player, _)| state.players.get(&player)) else {
            return Vec::new();
        };
        let mut all = BTreeMap::new();
        for stack in actor.inventory.slots().iter().flatten() {
            let raw = u32::try_from(stack.item_id.get()).unwrap_or(0);
            *all.entry(raw).or_default() += u32::from(stack.count);
        }
        all.retain(|raw, _| !matches!(raw, 18 | 32));
        all.into_iter().collect()
    }

    /// Describes a page as of now. Names that are not known yet are noted in `names`, and
    /// the page is made again once they are.
    pub(super) async fn sheet(
        &self,
        names: &Names,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        place: &Place,
        now: u64,
    ) -> ComfortResult<Sheet> {
        let gone = || ComfortError::not_found("this is not there any more");
        let (_, here) = self.here(state, slot).ok_or_else(gone)?;
        let mut sight = self.hub.sight();
        sight.items = self.ledger.sells_blocks();
        let bag = || self.for_sale(state, slot);
        let held = |raw| {
            let bag = bag();
            bag.iter().find(|(id, _)| *id == raw).map_or(0, |(_, n)| *n)
        };
        let credits = self.shops[slot].credits;
        let ledger = &self.ledger;
        let relations = self.hub.relations.newest();
        // The same answers as for the commands of a feature that is switched off.
        let off = match place {
            Place::Portal
            | Place::Friends(_)
            | Place::Everyone(_)
            | Place::EditFriends
            | Place::Trades
            | Place::Missing(_)
            | Place::Ignored(_)
            | Place::Contact(_) => !sight.social,
            Place::Message(_) | Place::Report(_) => !sight.social,
            Place::Restrictions | Place::Appeal(_) => !sight.social,
            _ => false,
        };
        if off {
            return Err(ComfortError::not_found("this is switched off"));
        }
        if let Some(sheet) = self.own_page(slot, place) {
            return sheet;
        }
        match place {
            Place::Missions => self.missions_page(account, now),
            Place::Achievements => self.achievements_page(account),
            Place::Collection(page) => self.collection_page(account, *page),
            Place::Events(page) => self.events_page(*page, now),
            Place::Event(id) => self.event_page(names, account, *id, now),
            Place::Diary(find, page) => self.diary_page(account, find, *page),
            // Drawn before.
            Place::Mail(_)
            | Place::Letter(_)
            | Place::WritingTo(_)
            | Place::Picking(..)
            | Place::Packing(..)
            | Place::Gemming(_)
            | Place::Guild
            | Place::Guilds(_)
            | Place::GuildCreate
            | Place::GuildInvites(_)
            | Place::GuildMembers(_)
            | Place::GuildMember(_)
            | Place::GuildTransfer
            | Place::GuildLeave
            | Place::GuildVault(_)
            | Place::GuildVaultPick(_)
            | Place::GuildVaultPut(_)
            | Place::GuildVaultTake(_)
            | Place::GuildVaultLog(_)
            | Place::GuildContributions(_)
            | Place::GuildContribPick(_)
            | Place::GuildContribPut(_)
            | Place::GuildLeaderboard(..) => Err(gone()),
            // Drawn above.
            Place::Status
            | Place::Titles
            | Place::Outfits
            | Place::Notebook(_)
            | Place::Writing(_) => Err(gone()),
            Place::Commands(_) | Place::Offered(..) => plain(place),
            // These change something, so `wares` draws them.
            Place::Items(..) | Place::Wardrobe(..) | Place::Fish(_) | Place::Pets(_) => Err(gone()),
            Place::People(page) => {
                let all = self.inside(state, &here);
                let s = Sheet::new("people", "Players here", FIST)?;
                let s = s.rows(&all, *page, Place::People, |i| {
                    let name = self.native_names[*i].clone().unwrap_or_default();
                    let own = if *i == slot { ", you" } else { "" };
                    let step = Step::Type(format!("/profile {name}"));
                    (format!("{name}{own}"), Some(step))
                });
                Ok(s.back_to_profile())
            }
            Place::Portal => {
                let groups = self.hub.groups.newest();
                let guild = match groups.of(account, GroupKind::Guild).is_some() {
                    true => "Show Guild Members",
                    false => "Create Guild",
                };
                Ok(Sheet::new("portal", "Social Portal", PORTAL)?
                    .go("friends", "Show Friends", Place::Friends(0))
                    .go("hub", "Community Hub", Place::Missing("Community Hub"))
                    .go("pupils", "Show Apprentices", Place::Missing("Apprentices"))
                    .go("guild", guild, Place::Guild)
                    .go("trades", "Trade History", Place::Trades)
                    .ends("Back"))
            }
            Place::Missing(label) => Ok(missing(label)?.back(Place::Portal)),
            Place::Trades => {
                let me = self.name_of(slot);
                let all = self.hub.diaries.of(account).trades();
                let s = Sheet::new("trades", &format!("{me}'s Trade History"), 242)?;
                let s = all.iter().fold(s, |s, t| s.text(t.as_str()).space());
                let s = s.when(all.is_empty(), |s| s.text("Nothing to show yet.").space());
                Ok(s.back(Place::Portal))
            }
            Place::Friends(page) => {
                let all: Vec<_> = relations.friends(account).collect();
                let here = all.iter().filter_map(|id| Some((*id, self.slot_of(*id)?)));
                let here: Vec<_> = here.collect();
                let title = format!("{} of {} Friends Online", here.len(), all.len());
                let asking: Vec<_> = relations.requests_to(account).collect();
                let s = Sheet::new("friends", &title, PORTAL)?;
                let s = asking.iter().take(ROWS).fold(s, |s, id| {
                    let label = format!("{} wants to be your friend", names.show(*id));
                    let step = Step::Go(Place::Contact(*id));
                    s.button(&format!("ask.{}", id.get()), &label, Tone::Primary, step)
                });
                let s = match (all.is_empty(), here.is_empty()) {
                    (true, _) => s.text(
                        RichText::new(
                            "You currently have no friends.  That's just sad.  To make some, press \
                             a person's wrench icon, then choose ",
                        )
                        .colored("Add as friend", TextColor::Purple)
                        .text("."),
                    ),
                    (_, true) => s.text("None of your friends are currently online."),
                    _ => s.rows(&here, *page, Place::Friends, |(id, i)| {
                        let there = match self.personas[*i].presence {
                            Presence::Online => "",
                            Presence::Busy => " (busy)",
                            Presence::Away => " (away)",
                        };
                        let step = Step::Go(Place::Contact(*id));
                        (format!("{}{there}", names.show(*id)), Some(step))
                    }),
                };
                let more = "Show offline and ignored too";
                Ok(s.space()
                    .go("everyone", more, Place::Everyone(0))
                    .go("edit", "Edit Friends", Place::EditFriends)
                    .back(Place::Portal))
            }
            Place::EditFriends => Ok(Sheet::new("edit", "Edit Friends", PORTAL)?
                .write("player", "Name of a player", 3, 20)
                .submit("add", "Add as friend", Tone::Plain, "/friend {player}")
                .submit(
                    "remove",
                    "Remove as friend",
                    Tone::Plain,
                    "/unfriend {player}",
                )
                .back(Place::Friends(0))),
            Place::Everyone(page) => {
                let all: Vec<_> = relations.friends(account).collect();
                let s = Sheet::new("everyone", "All Friends", PORTAL)?
                    .when(all.is_empty(), |s| s.text("Nobody yet."))
                    .rows(&all, *page, Place::Everyone, |id| {
                        let there = match self.slot_of(*id) {
                            Some(_) => "online",
                            None => "offline",
                        };
                        let step = Step::Go(Place::Contact(*id));
                        (format!("{} ({there})", names.show(*id)), Some(step))
                    })
                    .space()
                    .go("ignored", "Ignored players", Place::Ignored(0));
                Ok(s.back(Place::Friends(0)))
            }
            Place::Ignored(page) => {
                let all: Vec<_> = relations.ignored(account).collect();
                let s = Sheet::new("ignored", "Ignored players", FIST)?
                    .when(all.is_empty(), |s| s.text("You read everybody."))
                    .rows(&all, *page, Place::Ignored, |id| {
                        (names.show(*id), Some(Step::Go(Place::Contact(*id))))
                    });
                Ok(s.back(Place::Friends(0)))
            }
            Place::Contact(id) => {
                let (name, online) = (names.show(*id), self.slot_of(*id).is_some());
                let friends = relations.are_friends(account, *id);
                let asks = relations.requests_to(account).any(|from| from == *id);
                let is = |word, color, end| {
                    RichText::new(format!("{name} is "))
                        .colored(word, color)
                        .text(end)
                };
                let state = match (friends, online) {
                    _ if relations.ignores(account, *id) => "You do not read this player.".into(),
                    _ if asks => "Asks to be your friend.".into(),
                    (true, true) => is(
                        "online",
                        TextColor::Green,
                        " now, but has not made their location public to friends.",
                    ),
                    (true, false) => is("offline", TextColor::Red, "."),
                    _ => "Not your friend.".into(),
                };
                let s = Sheet::new("contact", &name, PORTAL)?.text(state).space();
                let s = if relations.ignores(account, *id) {
                    let line = format!("/unignore {name}");
                    s.types("read", "Read again", Tone::Primary, line)
                } else if asks {
                    s.types("accept", "Accept", Tone::Primary, format!("/friend {name}"))
                        .types(
                            "decline",
                            "Decline",
                            Tone::Plain,
                            format!("/unfriend {name}"),
                        )
                } else {
                    let message = Place::Message(name.clone());
                    s.when(online, |s| s.go("message", "Send message", message))
                        .when(friends, |s| {
                            let line = format!("/unfriend {name}");
                            s.types("unfriend", "Remove as friend", Tone::Plain, line)
                        })
                };
                Ok(s.back(Place::Friends(0)))
            }
            Place::Message(name) => message(name),
            Place::Report(name) => report(name),
            Place::Favorites => self.favorites(state, slot, account),
            Place::Worlds(page) => {
                worlds(&self.directory.worlds(state, account), here.as_str(), *page)
            }
            Place::World => {
                let land = self.land(&here).await?;
                let nobody = || ComfortError::not_found("nobody owns this world");
                let owner = land.access.owner().ok_or_else(nobody)?;
                world(&here, &names.show(owner), &land, account)
            }
            Place::Settings => settings(&self.land(&here).await?, account),
            Place::Members(_) | Place::Member(_) | Place::Rights(_) | Place::Log(_) => {
                let land = self.land(&here).await?;
                let list = &land.access;
                if !list.allows(account, WorldAction::ManageAccess) {
                    return Err(ComfortError::forbidden("only managers can read this"));
                }
                match place {
                    Place::Member(id) => member(list, *id, &names.show(*id), account),
                    Place::Rights(id) => rights(list, *id, &names.show(*id)),
                    Place::Log(page) => log(&land, names, *page),
                    Place::Members(page) => members(list, names, *page),
                    _ => Err(gone()),
                }
            }
            Place::Give => give(&here),
            Place::Market
            | Place::Auctions(_)
            | Place::Auction(_)
            | Place::NewAuction(_)
            | Place::AuctionOf(_)
            | Place::Offers(_)
            | Place::Offer(_)
            | Place::NewOffer(_)
            | Place::OfferOf(_)
            | Place::Shops(..) => {
                if !sight.market {
                    return Err(ComfortError::not_found("this is switched off"));
                }
                self.hub.may_trade(account, now)?;
                match place {
                    Place::Shops(find, page) => {
                        shops(&ledger.machines(account, find).await, &here, find, *page)
                    }
                    Place::Market => market(credits),
                    Place::NewAuction(page) => goods(&bag(), *page, true),
                    Place::AuctionOf(raw) => new_auction(*raw, held(*raw)),
                    Place::NewOffer(page) => goods(&bag(), *page, false),
                    Place::OfferOf(raw) => new_offer(*raw, held(*raw)),
                    Place::Auctions(page) => auctions(&ledger.auctions(account).await, *page),
                    Place::Offers(page) => offers(&ledger.offers(account).await, *page),
                    Place::Auction(id) => {
                        let all = ledger.auctions(account).await;
                        let one = all.iter().find(|a| a.id == *id).ok_or_else(gone)?;
                        auction(one, credits)
                    }
                    Place::Offer(id) => {
                        let all = ledger.offers(account).await;
                        let one = all.iter().find(|o| o.id == *id).ok_or_else(gone)?;
                        offer(one, credits)
                    }
                    _ => Err(gone()),
                }
            }
            Place::Restrictions => restrictions(&self.hub.restrictions(account, now), now),
            Place::Appeal(id) => appeal(*id),
            Place::Plea(id) => {
                let open = self.hub.appeals(account, now)?;
                let one = open.iter().find(|(s, _)| s.id == *id).ok_or_else(gone)?;
                let by = one.0.by.map_or("the server".into(), |by| names.show(by));
                plea(*one, (&names.show(one.0.target), &by), now)
            }
            Place::Reports(_) | Place::Case(_) => {
                let asked = self.hub.appeals(account, now)?;
                let open = self.hub.reports(account, now)?;
                if let Place::Case(id) = place {
                    let r = open.iter().find(|r| r.id == *id).ok_or_else(gone)?;
                    return case(r, &names.show(r.from), &names.show(r.about));
                }
                let page = match place {
                    Place::Reports(page) => *page,
                    _ => 0,
                };
                let s = Sheet::new("reports", "Reports", WRENCH)?
                    .when(page == 0, |s| {
                        let few = asked.iter().take(10);
                        let s = few.fold(s, |s, (one, _)| {
                            let who = names.show(one.target);
                            let label = format!("Appeal of {who} against {}", one.id);
                            s.go(&format!("plea.{}", one.id), &label, Place::Plea(one.id))
                        });
                        let more = asked.len().saturating_sub(10);
                        s.when(more > 0, |s| s.text(format!("{more} more appeals wait.")))
                    })
                    .when(open.is_empty(), |s| s.text("No open reports."))
                    .rows(&open, page, Place::Reports, |r| {
                        let (from, about) = (names.show(r.from), names.show(r.about));
                        let text: String = r.text.chars().take(80).collect();
                        let step = Step::Go(Place::Case(r.id));
                        (
                            format!("{}. {from} about {about}: {text}", r.id),
                            Some(step),
                        )
                    });
                Ok(s.back_to_profile())
            }
        }
    }

    /// Slots of the players in a world.
    fn inside(&self, state: &EngineState, world: &WorldId) -> Vec<usize> {
        let here = |i: &usize| self.here(state, *i).is_some_and(|(_, w)| w == *world);
        (0..LIMIT).filter(here).collect()
    }

    /// Follows a button of a page.
    pub(super) async fn follow_step(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (step, values): (&Step, &Values),
        now: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        match step {
            Step::Go(place) => {
                let ask = Ask::Show(place.clone());
                let result = self.carry_out(store, state, slot, account, ask, now).await;
                Ok(self.reply(slot, result))
            }
            Step::Type(line) => {
                let line = filled(line, values);
                self.typed(store, state, slot, account, &line, now).await
            }
            Step::Note(page) => {
                let text = values.text("note").unwrap_or_default().to_owned();
                let result = self.wish(state, slot, account, Wish::Note(*page, text));
                Ok(self.reply(slot, result))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{parse_response, NativeRenderer, Renderer};
    use crate::dialogs::{DialogSessions, Outcome};

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    /// Markup and steps. Every button must do something.
    fn drawn(sheet: ComfortResult<Sheet>) -> (String, Steps) {
        let (dialog, view) = sheet.unwrap().finish().unwrap();
        let View::Menu(steps) = view else {
            panic!("no menu")
        };
        let buttons = dialog.buttons().filter(|b| b.kind != ButtonKind::Close);
        let keys: Vec<_> = buttons.map(|b| b.action.clone()).collect();
        assert_eq!(keys.len(), steps.len());
        assert!(keys.iter().all(|k| steps.contains_key(k)), "{keys:?}");
        (NativeRenderer.render(&dialog, "kd_1").unwrap(), steps)
    }
    fn sale(yours: bool, leading: bool, bids: bool) -> Auctioned {
        Auctioned {
            id: "3".into(),
            item: ItemId::new(2).unwrap(),
            count: 5,
            next_bid: 40,
            left_ms: 60_000,
            yours,
            leading,
            bids,
        }
    }

    /// Answers a page as a client would. The command, or nothing if it was refused.
    fn pressed(sheet: Sheet, button: &str, fields: &str) -> Option<String> {
        let (dialog, view) = sheet.finish().unwrap();
        let session = crate::base::SessionId::new(1).unwrap();
        let mut sessions = DialogSessions::new(1_000);
        sessions.open(session, dialog, view, 0);
        let token = sessions.current(session).unwrap().1.to_owned();
        let packet =
            format!("action|dialog_return\ndialog_name|{token}\nbuttonClicked|{button}\n{fields}");
        let answer = parse_response(&packet).unwrap();
        let Ok(Outcome::Submitted(sent)) = sessions.respond(session, &answer, 1, |_| false) else {
            return None;
        };
        let View::Menu(steps) = &*sent.state else {
            return None;
        };
        match &steps[button] {
            Step::Type(line) => Some(filled(line, &sent.values)),
            Step::Go(_) | Step::Note(_) => None,
        }
    }

    #[test]
    fn fields_become_part_of_a_command_and_never_of_its_form() {
        let send = |text: &str| pressed(message("Bravo").unwrap(), "send", &format!("text|{text}"));
        assert_eq!(send("hello there").unwrap(), "/msg Bravo hello there");
        assert_eq!(
            send("{text} {player}").unwrap(),
            "/msg Bravo {text} {player}"
        );
        assert!(send("").is_none());
        let bid = |n: &str| {
            let sheet = auction(&sale(false, false, true), 100).unwrap();
            pressed(sheet, "bid", &format!("gems|{n}"))
        };
        assert_eq!(bid("55").unwrap(), "/auction bid 3 55");
        // Too low, more than there is, and no number.
        for wrong in ["39", "101", "x", "55 1"] {
            assert!(bid(wrong).is_none(), "{wrong}");
        }
        let sell = pressed(
            new_auction(2, 7).unwrap(),
            "sell",
            "count|7\nminimum|10\nhours|2",
        );
        assert_eq!(sell.unwrap(), "/auction sell 2 7 10 2h");
    }

    #[test]
    fn a_page_offers_only_what_can_work() {
        let has = |sheet, key: &str| drawn(sheet).1.contains_key(key);
        assert!(has(auction(&sale(false, false, true), 40), "bid"));
        assert!(!has(auction(&sale(false, false, true), 39), "bid"));
        assert!(!has(auction(&sale(false, true, true), 100), "bid"));
        assert!(has(auction(&sale(true, false, false), 100), "cancel"));
        assert!(!has(auction(&sale(true, false, true), 100), "cancel"));
        assert!(has(new_auction(10, 7), "sell") && !has(new_offer(10, 0), "sell"));
        let (markup, steps) = drawn(goods(&[(3, 4), (100, 9)], 0, false));
        assert!(markup.contains("Dirt Seed, you have 4") && markup.contains("Wood Block"));
        assert_eq!(steps["row.1"], Step::Go(Place::OfferOf(100)));
        assert!(!has(goods(&[], 0, true), "row.0"));
    }

    #[test]
    fn roles_can_only_be_given_below_the_own_one() {
        let (owner, admin, builder) = (who(1), who(2), who(3));
        let mut list = AccessList::owned_by(owner);
        list.set(owner, admin, Access::Manage).unwrap();
        list.set(owner, builder, Access::Build).unwrap();
        let steps = drawn(member(&list, builder, "Bravo", admin)).1;
        assert!(steps.contains_key("visitor") && steps.contains_key("ban"));
        assert!(!steps.contains_key("administrator") && !steps.contains_key("co-owner"));
        assert_eq!(
            drawn(member(&list, admin, "Alpha", admin)).1.len(),
            1,
            "only the way back"
        );
        let (markup, steps) = drawn(rights(&list, builder, "Bravo"));
        assert!(markup.contains("break: yes") && markup.contains("access: no"));
        assert_eq!(steps["break"], Step::Type("/world deny Bravo break".into()));
        assert!(!steps.contains_key("transfer"));
    }

    #[test]
    fn long_lists_have_pages_and_ask_only_for_visible_names() {
        let mut list = AccessList::owned_by(who(1));
        for n in 2..22 {
            list.set(who(1), who(n), Access::Build).unwrap();
        }
        // The last page, also when the list has become shorter in the meantime.
        for (page, rows, next, previous) in
            [(0, 8, true, false), (1, 8, true, true), (9, 4, false, true)]
        {
            let steps = drawn(members(&list, &Names::default(), page)).1;
            let count = steps.keys().filter(|k| k.starts_with("row.")).count();
            assert_eq!(count, rows, "{page}");
            assert_eq!(steps.contains_key("next"), next);
            assert_eq!(steps.contains_key("previous"), previous);
        }
    }

    #[test]
    fn names_and_reports_cannot_add_markup() {
        let r = crate::social::Report {
            id: 4,
            from: who(1),
            about: who(2),
            text: "a|b\nadd_button|x|y`4".into(),
            at: 0,
            closed: None,
        };
        let markup = drawn(case(&r, "Alpha", "Bravo")).0;
        assert!(!markup.contains("\nadd_button|x"), "{markup}");
        assert!(markup.contains("a/b add_button/x/y'4"));
    }
}
