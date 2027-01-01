//! Chat lines and commands of players in a world. The text only names what is
//! wanted. Who is asking, where they are and what they may do comes from the
//! authenticated connection and the ledger.
//!
//! Replies use packets the listener already sent before: console lines, panels,
//! the inventory and the credit balance.
use super::menus::{Place, Sheet, Sight};
use super::persona::Wish;
use super::pets::Page;
use super::questions::Names;
use super::records::{Document, Follow};
use super::tools::{Change, Rights, Unconfirmed};
use super::*;
use crate::base::{ComfortResult, PermissionId, TilePos, TileRect};
use crate::commands::{Actor, Argument, Command as Definition, Commands, Environment, NoDirectory};
use crate::events::{Calendar, Packs};
use crate::gameplay::{Progress, QuestLogs};
use crate::logon;
use crate::messages::Recipient;
use crate::permissions::{Access, AccessChange, Permissions, RoleBuilder, Scope, WorldAction};
use crate::players::{Location, Presence, Title};
use crate::social::{
    Channel, Chat, ChatContext, Groups, GuildLeague, Moderation, Relations, SanctionKind,
    WordFilter,
};
use crate::text::{escape_native, format, RichText};
use crate::worlds::{Policy, WorldSettings};
use std::collections::{BTreeMap, BTreeSet};

const GLOBAL_SLOW_MS: u64 = 10_000;
const OFFER_MS: u64 = 60_000;
/// Frames the network helper accepts with one event, see `deliver_observers`.
const MAX_FRAMES: usize = 128;
/// Kinds of game packets that the network helper passes on. It has the same list.
const SHARED_KINDS: [u8; 13] = [0, 1, 3, 5, 8, 9, 12, 14, 15, 19, 20, 31, 33];
/// Undelivered pushes beyond this are dropped, oldest first.
const MAX_QUEUE: usize = 1024;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Features {
    pub social: bool,
    pub market: bool,
}
impl Features {
    pub fn any(self) -> bool {
        self.social || self.market
    }
}

#[derive(Debug, Default)]
pub(super) struct Counts {
    pub denied_edits: u64,
    pub refused_entries: u64,
    commands: u64,
    refused: u64,
    policy: u64,
    messages: u64,
    pub(super) market: u64,
    dropped: u64,
}

/// What a command asks for. Names are resolved later, against the account store.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ask {
    Help(String),
    /// A page of the menu.
    Show(Place),
    World,
    Role(String, Access),
    Unlist(String),
    Right(String, WorldAction, Option<bool>),
    Open(bool),
    Limit(u16),
    Listed(bool),
    Transfer(String),
    Accept,
    /// Out of this world, until taken off the list.
    Exclude(String),
    Kick(String),
    Pull(String),
    Warp(String),
    GoHome,
    SetHome,
    Respawn,
    Time,
    Stats,
    /// Something about oneself.
    Persona(Wish),
    Outfit(String),
    Redeem(String),
    /// What an announcement would say and cost.
    Announcement(String),
    /// Pays for it and sends it.
    Announce(String),
    Unannounce,
    Mail(super::mail::Errand),
    Guild(super::guilds::Act),
    Mission(super::missions::Act, String),
    Event(super::events::Act),
    Global(String),
    Whisper(String, String),
    Answer(String),
    Emote(String),
    Ignore(String, bool),
    Friend(String, bool),
    Auction((u64, u32), u64, u64),
    Bid(String, u64),
    CancelAuction(String),
    Offer((u64, u32), u64, u32),
    Buy(String, u32, u32),
    Reprice(String, u64),
    CloseOffer(String),
    Claim,
    Trade(String),
    Give(u32, u32, u64),
    AcceptTrade(u32),
    LeaveTrade,
    Profile(String),
    Report(String, String),
    CloseReport(u64),
    Appeal(u64, String),
    /// Whether the sanction is lifted, and why.
    Decide(u64, bool, String),
    /// Without a duration it is permanent.
    Sanction(SanctionKind, String, Option<u64>, String),
    Pardon(SanctionKind, String, String),
    Void(String),
    Fill(Option<u16>, TilePos, TilePos),
}

pub(super) enum Reply {
    Line(String),
    Page(Box<Sheet>),
    /// A packet that is ready, such as a new position.
    Raw(Arc<[u8]>),
}
pub(super) fn say(text: impl Into<String>) -> ComfortResult<Reply> {
    Ok(Reply::Line(text.into()))
}

pub(super) struct Hub {
    pub features: Features,
    pub counts: Counts,
    commands: Commands<Vec<Ask>>,
    chat: Chat,
    pub(super) relations: Document<Relations>,
    moderation: Document<Moderation>,
    pub(super) looks: Document<crate::inventory::Looks>,
    pub(super) kennels: Document<crate::inventory::Kennels>,
    /// Changes with every block, so it is stored only now and then.
    pub(super) visits: super::greeting::Visits,
    pub(super) standings: Progress,
    progress: Document<Progress>,
    pub(super) mailings: Vec<super::mail::Mailing>,
    /// When somebody wrote last.
    pub(super) mailed: BTreeMap<AccountId, u64>,
    /// Counted with every block as well.
    pub(super) quests: QuestLogs,
    quest_logs: Document<QuestLogs>,
    pub(super) quests_due: Option<Instant>,
    pub(super) feats: super::achievements::Feats,
    feat_logs: Document<super::achievements::Feats>,
    pub(super) feats_due: Option<Instant>,
    /// Rewards of achievements that are on their way to the store.
    pub(super) earning: BTreeSet<(AccountId, usize)>,
    pub(super) diaries: super::diary::Diaries,
    diary_logs: Document<super::diary::Diaries>,
    pub(super) diaries_due: Option<Instant>,
    /// Rewards whose payment is not stored yet.
    pub(super) claiming: BTreeSet<(AccountId, crate::base::DefId)>,
    #[cfg(test)]
    pub(super) cues: Vec<(AccountId, super::sounds::Cue)>,
    /// When the standings have to be stored. None if nothing has changed.
    pub(super) progress_due: Option<Instant>,
    next_purge: u64,
    pub(super) groups: Document<Groups>,
    /// Points of the guilds, and when they have to be stored. The next change of the record
    /// stores all of it.
    pub(super) league: GuildLeague,
    pub(super) league_log: Document<GuildLeague>,
    pub(super) league_due: Option<Instant>,
    /// When notes about vaults have to be written again from the ledger.
    pub(super) vaults_due: Option<Instant>,
    pub(super) claiming_guild: BTreeSet<(AccountId, u64)>,
    /// Events, their packs, and when the calendar has to be stored.
    pub(super) calendar: Calendar,
    pub(super) calendar_log: Document<Calendar>,
    pub(super) calendar_due: Option<Instant>,
    pub(super) packs: Packs,
    pub(super) claiming_event: BTreeSet<(AccountId, u64)>,
    /// The weather that events bring to all worlds at the moment.
    pub(super) event_weather: Option<u8>,
    pub(super) vault_seq: u64,
    pub(super) contrib_seq: u64,
    /// Operators named in the server's environment. Not changeable by players.
    permissions: Permissions,
    /// Recipient of a world, then world, owner and end of the offer.
    transfers: BTreeMap<AccountId, (WorldId, AccountId, u64)>,
    /// By the account that started the trade.
    pub(super) deals: BTreeMap<AccountId, trading::Deal>,
    queue: VecDeque<(u64, Vec<u8>)>,
    /// Who sent the last private line to an account.
    pub(super) heard_from: BTreeMap<AccountId, AccountId>,
    pub(super) meals: BTreeMap<AccountId, super::kitchen::Meals>,
    pub(super) effects: BTreeMap<AccountId, super::effects::Effects>,
    pub(super) lines: BTreeMap<AccountId, super::fishing::Line>,
    pub(super) fights: super::pets::Fights,
    pub(super) codes: super::codes::Codes,
    pub(super) announce: super::announce::Announcer,
    /// Where players meet outside of the game.
    pub(super) community: Option<String>,
    pub(super) guesses: super::passage::Guesses,
    /// Records suspicious actions. Observe mode only: nothing is refused.
    pub(super) guard: crate::security::Guard,
    pub(super) since: Instant,
}

pub(super) type Definitions = Definition<Vec<Ask>>;
pub(super) fn command(
    name: &str,
    about: &str,
    arguments: impl IntoIterator<Item = Argument>,
    intent: impl Fn(&crate::commands::Call) -> ComfortResult<Ask> + Send + Sync + 'static,
) -> Definitions {
    let start = Definition::new(name, about);
    arguments
        .into_iter()
        .fold(start, Definition::argument)
        .run(move |out: &mut Vec<Ask>, call| {
            out.push(intent(call)?);
            Ok(RichText::default())
        })
}
pub(super) fn group(name: &str, about: &str, parts: Vec<Definitions>) -> Definitions {
    parts
        .into_iter()
        .fold(Definition::new(name, about), Definition::subcommand)
}
fn goods() -> [Argument; 2] {
    [Argument::word("item"), Argument::integer("count", 1, 200)]
}
pub(super) fn small<T: TryFrom<i64>>(call: &crate::commands::Call, name: &str) -> ComfortResult<T> {
    T::try_from(call.integer(name)?).map_err(|_| ComfortError::validation("number out of range"))
}
fn picked(call: &crate::commands::Call) -> ComfortResult<(u64, u32)> {
    let item = blocks::named(call.text("item")?);
    let item = item.ok_or_else(|| {
        ComfortError::not_found("no such item. Write its number, or its name like wood_block")
    })?;
    Ok((item.into(), small(call, "count")?))
}

fn world_commands() -> Definitions {
    let player = || Argument::word("player");
    let rights: Vec<_> = WorldAction::ALL
        .iter()
        .filter(|a| **a != WorldAction::TransferOwnership)
        .map(|a| a.name())
        .collect();
    let right = |name: &str, about: &str, allowed: Option<bool>| {
        command(
            name,
            about,
            [player(), Argument::one_of("right", &rights)],
            move |c| {
                let action = WorldAction::parse(c.text("right")?)
                    .ok_or_else(|| ComfortError::validation("unknown right"))?;
                Ok(Ask::Right(c.text("player")?.into(), action, allowed))
            },
        )
    };
    let roles = ["visitor", "builder", "administrator", "co-owner"];
    group(
        "world",
        "Ownership and rights of this world",
        vec![
            command("info", "Owner, your role and members", [], |_| {
                Ok(Ask::World)
            }),
            command("log", "Latest changes of rights", [], |_| {
                Ok(Ask::Show(Place::Log(0)))
            }),
            command(
                "role",
                "Give a player a role",
                [player(), Argument::one_of("role", &roles)],
                |c| {
                    let level = match c.text("role")? {
                        "visitor" => Access::Visit,
                        "builder" => Access::Build,
                        "administrator" => Access::Manage,
                        "co-owner" => Access::CoOwner,
                        _ => return Err(ComfortError::validation("unknown role")),
                    };
                    Ok(Ask::Role(c.text("player")?.into(), level))
                },
            ),
            command("remove", "Take a player off the list", [player()], |c| {
                Ok(Ask::Unlist(c.text("player")?.into()))
            }),
            command("ban", "Keep a player out of this world", [player()], |c| {
                Ok(Ask::Exclude(c.text("player")?.into()))
            }),
            right("allow", "Add one right to a role", Some(true)),
            right("deny", "Take one right from a role", Some(false)),
            right("reset", "Return one right to the role", None),
            command("open", "Let everyone build", [], |_| Ok(Ask::Open(true))),
            command("lock", "Only listed players build", [], |_| {
                Ok(Ask::Open(false))
            }),
            command(
                "limit",
                "Most players at a time",
                [Argument::integer("players", 1, LIMIT as i64)],
                |c| Ok(Ask::Limit(small(c, "players")?)),
            ),
            command("show", "List this world in the menu", [], |_| {
                Ok(Ask::Listed(true))
            }),
            command("hide", "Remove this world from the menu", [], |_| {
                Ok(Ask::Listed(false))
            }),
            command(
                "transfer",
                "Offer this world to a player",
                [player()],
                |c| Ok(Ask::Transfer(c.text("player")?.into())),
            ),
            command("accept", "Accept a world offered to you", [], |_| {
                Ok(Ask::Accept)
            }),
        ],
    )
}

fn essential_commands() -> Vec<Definitions> {
    let [events, event] = super::events::commands();
    let plain =
        |name: &str, about: &str, ask: Ask| command(name, about, [], move |_| Ok(ask.clone()));
    let player = |name: &str, about: &str, make: fn(String) -> Ask| {
        command(name, about, [Argument::word("player")], move |c| {
            Ok(make(c.text("player")?.into()))
        })
    };
    vec![
        plain(
            "worlds",
            "Worlds and who is there",
            Ask::Show(Place::Worlds(0)),
        )
        .alias("online"),
        command(
            "warp",
            "Go to another world",
            [Argument::word("world")],
            |c| Ok(Ask::Warp(c.text("world")?.into())),
        ),
        plain("home", "Go to your home", Ask::GoHome),
        plain("sethome", "Make this spot your home", Ask::SetHome).alias("checkpoint"),
        plain("respawn", "Back to safe ground", Ask::Respawn),
        plain("time", "Time of the server", Ask::Time),
        command(
            "status",
            "Tell friends whether you have time",
            [Argument::one_of(
                "status",
                &Presence::ALL.map(Presence::name),
            )],
            |c| {
                let status = Presence::parse(c.text("status")?);
                let status = status.ok_or_else(|| ComfortError::validation("unknown status"))?;
                Ok(Ask::Persona(Wish::Presence(status)))
            },
        ),
        command(
            "title",
            "Titles beside your name",
            [Argument::one_of("title", &Title::ALL.map(Title::name)).optional()],
            |c| match c.text("title") {
                Ok(name) => {
                    let title = Title::parse(name);
                    let title = title.ok_or_else(|| ComfortError::validation("unknown title"))?;
                    Ok(Ask::Persona(Wish::Title(title)))
                }
                Err(_) => Ok(Ask::Show(Place::Titles)),
            },
        ),
        plain(
            "favorites",
            "Worlds you want to find again",
            Ask::Show(Place::Favorites),
        ),
        command(
            "favorite",
            "Add a world to your favorites, or remove it",
            [
                Argument::one_of("what", &["add", "remove"]),
                Argument::word("world").optional(),
            ],
            |c| {
                let name = c.try_text("world").map(str::to_owned);
                let add = c.text("what")? == "add";
                Ok(Ask::Persona(Wish::Favorite(name, add)))
            },
        ),
        command(
            "redeem",
            "Use a code that an operator gave you",
            [Argument::word("code")],
            |c| Ok(Ask::Redeem(c.text("code")?.into())),
        ),
        plain(
            "outfits",
            "Clothes you have put together",
            Ask::Show(Place::Outfits),
        ),
        command(
            "outfit",
            "Keep what you wear under a name, wear it or remove it",
            [
                Argument::one_of("what", &["save", "wear", "remove"]),
                Argument::word("name"),
            ],
            |c| {
                let name = c.text("name")?.to_owned();
                Ok(match c.text("what")? {
                    "wear" => Ask::Outfit(name),
                    what => Ask::Persona(Wish::Outfit(name, what == "save")),
                })
            },
        ),
        plain(
            "missions",
            "What to do, and rewards",
            Ask::Show(Place::Missions),
        )
        .alias("quests"),
        plain(
            "achievements",
            "What you have done so far, and what comes next",
            Ask::Show(Place::Achievements),
        ),
        plain(
            "collection",
            "All kinds of things you have ever had",
            Ask::Show(Place::Collection(0)),
        ),
        command(
            "mission",
            "Start a mission, take its reward or give it up",
            [
                Argument::one_of("what", &["start", "claim", "drop"]),
                Argument::one_of("mission", &super::missions::ids()),
            ],
            |c| {
                use super::missions::Act;
                let act = match c.text("what")? {
                    "start" => Act::Start,
                    "claim" => Act::Claim,
                    _ => Act::Drop,
                };
                Ok(Ask::Mission(act, c.text("mission")?.into()))
            },
        ),
        plain("notes", "Your notebook", Ask::Show(Place::Notebook(0))),
        plain("stats", "Players, worlds and uptime", Ask::Stats),
        player("kick", "Send a player to the entrance", Ask::Kick),
        player("pull", "Bring a player to you", Ask::Pull),
        events,
        event,
    ]
}

fn social_commands() -> Vec<Definitions> {
    let player = || Argument::word("player");
    let toggle = |name: &str, about: &str, make: fn(String) -> Ask| {
        command(name, about, [player()], move |c| {
            Ok(make(c.text("player")?.into()))
        })
    };
    vec![
        command(
            "all",
            "Speak to every world",
            [Argument::text("text")],
            |c| Ok(Ask::Global(c.text("text")?.into())),
        ),
        command(
            "msg",
            "Speak to one player",
            [player(), Argument::text("text")],
            |c| {
                Ok(Ask::Whisper(
                    c.text("player")?.into(),
                    c.text("text")?.into(),
                ))
            },
        ),
        command(
            "reply",
            "Answer the last private line",
            [Argument::text("text")],
            |c| Ok(Ask::Answer(c.text("text")?.into())),
        )
        .alias("r"),
        command(
            "me",
            "Say what you are doing",
            [Argument::text("text")],
            |c| Ok(Ask::Emote(c.text("text")?.into())),
        ),
        command("who", "Players in this world", [], |_| {
            Ok(Ask::Show(Place::People(0)))
        }),
        toggle("ignore", "Stop reading a player", |n| Ask::Ignore(n, true)),
        toggle("unignore", "Read a player again", |n| Ask::Ignore(n, false)),
        toggle("friend", "Ask for or accept friendship", |n| {
            Ask::Friend(n, true)
        }),
        toggle("unfriend", "End or decline a friendship", |n| {
            Ask::Friend(n, false)
        }),
        command("friends", "Friends and open requests", [], |_| {
            Ok(Ask::Show(Place::Friends(0)))
        }),
        command(
            "announce",
            "Say something to every world, for gems. Shows the price first",
            [Argument::text("text")],
            |c| Ok(Ask::Announcement(c.text("text")?.into())),
        )
        .alias("sb"),
        command(
            "announce-send",
            "Pay for an announcement without looking at it first",
            [Argument::text("text")],
            |c| Ok(Ask::Announce(c.text("text")?.into())),
        ),
        command(
            "announce-cancel",
            "Take your announcement back before it goes out",
            [],
            |_| Ok(Ask::Unannounce),
        ),
        mail_commands(),
        super::guilds::commands(),
    ]
}

fn mail_commands() -> Definitions {
    use super::mail::Errand;
    let player = || Argument::word("player");
    let words = || Argument::text("text");
    let number = |name: &str| Argument::integer(name, 0, i64::MAX);
    let [item, count] = goods();
    let id = |c: &crate::commands::Call, name: &str| small::<u64>(c, name);
    group(
        "mail",
        "Letters, also to players who are away",
        vec![
            command("list", "Your letters", [], |_| {
                Ok(Ask::Show(Place::Mail(0)))
            }),
            command("to", "Write a letter on a page", [player()], |c| {
                Ok(Ask::Show(Place::WritingTo(c.text("player")?.into())))
            }),
            command("pack", "Choose goods for a friend", [player()], |c| {
                Ok(Ask::Show(Place::Picking(c.text("player")?.into(), 0)))
            }),
            command("write", "Send a letter", [player(), words()], |c| {
                let (to, text) = (c.text("player")?.into(), c.text("text")?.into());
                Ok(Ask::Mail(Errand::Write(to, text)))
            }),
            command(
                "send",
                "Send goods to a friend",
                [
                    player(),
                    item,
                    count,
                    Argument::integer("gems", 0, 1_000_000),
                    words(),
                ],
                |c| {
                    let (raw, count) = picked(c)?;
                    let raw =
                        u32::try_from(raw).map_err(|_| ComfortError::validation("no such item"))?;
                    let gems = small::<u64>(c, "gems")?;
                    let (to, text) = (c.text("player")?.into(), c.text("text")?.into());
                    Ok(Ask::Mail(Errand::Send(to, raw, count, gems, text)))
                },
            ),
            command(
                "gems",
                "Send only gems to a friend",
                [player(), Argument::integer("gems", 1, 1_000_000), words()],
                |c| {
                    let (to, text) = (c.text("player")?.into(), c.text("text")?.into());
                    let gems = small::<u64>(c, "gems")?;
                    Ok(Ask::Mail(Errand::Send(to, 0, 0, gems, text)))
                },
            ),
            command(
                "delete",
                "Throw a letter away",
                [number("letter")],
                move |c| Ok(Ask::Mail(Errand::Delete(id(c, "letter")?))),
            ),
            command(
                "take",
                "Take goods out of a letter",
                [number("parcel"), number("revision"), number("letter")],
                move |c| {
                    let (parcel, revision) = (id(c, "parcel")?, id(c, "revision")?);
                    Ok(Ask::Mail(Errand::Take(parcel, revision, id(c, "letter")?)))
                },
            ),
        ],
    )
}

fn market_commands() -> Vec<Definitions> {
    let id = || Argument::word("id");
    let price = |name: &str| Argument::integer(name, 1, 1_000_000);
    let [kind, count] = goods();
    let shops = command(
        "shops",
        "Find goods in DigiVends of all worlds",
        [Argument::text("name").optional()],
        |c| {
            let name = c.try_text("name").unwrap_or("").to_owned();
            Ok(Ask::Show(Place::Shops(name, 0)))
        },
    );
    let auction = group(
        "auction",
        "Sell to the highest bidder",
        vec![
            command("list", "Running auctions", [], |_| {
                Ok(Ask::Show(Place::Auctions(0)))
            }),
            command(
                "sell",
                "Start an auction",
                [
                    kind,
                    count,
                    price("minimum"),
                    Argument::duration("time", 86_400_000),
                ],
                |c| {
                    let ms = c.duration("time")?;
                    if ms < 10_000 {
                        return Err(ComfortError::validation("at least 10 seconds"));
                    }
                    Ok(Ask::Auction(picked(c)?, small(c, "minimum")?, ms))
                },
            ),
            command("bid", "Bid gems", [id(), price("gems")], |c| {
                Ok(Ask::Bid(c.text("id")?.into(), small(c, "gems")?))
            }),
            command("cancel", "End an auction without bids", [id()], |c| {
                Ok(Ask::CancelAuction(c.text("id")?.into()))
            }),
        ],
    );
    let [kind, count] = goods();
    let offer = group(
        "offer",
        "Sell at a fixed price",
        vec![
            command("list", "Everything on offer", [], |_| {
                Ok(Ask::Show(Place::Offers(0)))
            }),
            command(
                "sell",
                "Offer packs of items",
                [
                    kind,
                    count,
                    price("price"),
                    Argument::integer("packs", 1, 200),
                ],
                |c| {
                    Ok(Ask::Offer(
                        picked(c)?,
                        small(c, "price")?,
                        small(c, "packs")?,
                    ))
                },
            ),
            command(
                "buy",
                "Buy packs of a listed version",
                [
                    id(),
                    Argument::integer("version", 1, i64::from(u32::MAX)),
                    Argument::integer("packs", 1, 200),
                ],
                |c| {
                    Ok(Ask::Buy(
                        c.text("id")?.into(),
                        small(c, "version")?,
                        small(c, "packs")?,
                    ))
                },
            ),
            command("price", "Change your price", [id(), price("price")], |c| {
                Ok(Ask::Reprice(c.text("id")?.into(), small(c, "price")?))
            }),
            command("close", "Take your goods back", [id()], |c| {
                Ok(Ask::CloseOffer(c.text("id")?.into()))
            }),
        ],
    );
    let trade = group(
        "trade",
        "Exchange with a player in this world",
        vec![
            command(
                "with",
                "Invite a player, or answer them",
                [Argument::word("player")],
                |c| Ok(Ask::Trade(c.text("player")?.into())),
            ),
            command(
                "give",
                "Set what you give",
                [
                    Argument::integer("dirt", 0, 200),
                    Argument::integer("rock", 0, 200),
                    Argument::integer("gems", 0, 1_000_000),
                ],
                |c| {
                    Ok(Ask::Give(
                        small(c, "dirt")?,
                        small(c, "rock")?,
                        small(c, "gems")?,
                    ))
                },
            ),
            command(
                "accept",
                "Accept the version you were shown",
                [Argument::integer("version", 1, i64::from(u32::MAX))],
                |c| Ok(Ask::AcceptTrade(small(c, "version")?)),
            ),
            command("cancel", "Leave the trade", [], |_| Ok(Ask::LeaveTrade)),
        ],
    );
    let claim = command("claim", "Fetch goods that waited for room", [], |_| {
        Ok(Ask::Claim)
    });
    let market = command("market", "Buy and sell", [], |_| {
        Ok(Ask::Show(Place::Market))
    });
    vec![market, auction, offer, shops, trade, claim]
}

const OPERATOR: &str = "operator";
const VOID: &str = "market.void";
const FILL: &str = "world.fill";
const BAN: &str = "moderation.ban";
pub(super) const GUILD_SETTLE: &str = "guild.settle";
const DAY_MS: u64 = 24 * 60 * 60_000;
/// How long closed reports and ended sanctions are kept, as the owner decided.
const KEEP_REPORTS_MS: u64 = 90 * DAY_MS;
const KEEP_SANCTIONS_MS: u64 = 365 * DAY_MS;
const PURGE_EVERY_MS: u64 = 60 * 60_000;

fn staff_commands(features: Features) -> Vec<Definitions> {
    let needs = |c: Definitions, permission: &str| {
        c.requires(PermissionId::parse(permission).expect("valid permission"))
    };
    let player = || Argument::word("player");
    let kind = || Argument::one_of("kind", &["mute", "trade"]);
    let parse = |c: &crate::commands::Call| -> ComfortResult<SanctionKind> {
        Ok(match c.text("kind")? {
            "mute" => SanctionKind::Mute,
            _ => SanctionKind::TradeRestriction,
        })
    };
    // Bans do not depend on a feature, because every build must be able to keep
    // someone out.
    let ban = |name: &str, about: &str, arguments: Vec<Argument>, timed: bool| {
        let c = command(name, about, arguments, move |c| {
            Ok(Ask::Sanction(
                SanctionKind::Ban,
                c.text("player")?.into(),
                match timed {
                    true => Some(c.duration("time")?),
                    false => None,
                },
                c.text("reason")?.into(),
            ))
        });
        needs(c, BAN)
    };
    let reason = || Argument::text("reason");
    let unban = command(
        "unban",
        "Let an account in again",
        [player(), reason()],
        |c| {
            Ok(Ask::Pardon(
                SanctionKind::Ban,
                c.text("player")?.into(),
                c.text("reason")?.into(),
            ))
        },
    );
    let mut out = vec![
        ban(
            "ban",
            "Keep an account out for good",
            vec![player(), reason()],
            false,
        ),
        ban(
            "tempban",
            "Keep an account out for a time",
            vec![
                player(),
                Argument::duration("time", 365 * 86_400_000),
                reason(),
            ],
            true,
        ),
        needs(unban, BAN),
    ];
    if features.social {
        out.push(command(
            "report",
            "Tell the operators about a player",
            [player(), Argument::text("text")],
            |c| {
                Ok(Ask::Report(
                    c.text("player")?.into(),
                    c.text("text")?.into(),
                ))
            },
        ));
        let list = command("reports", "Open reports", [], |_| {
            Ok(Ask::Show(Place::Reports(0)))
        });
        out.push(needs(list, "moderation.view"));
        let close = command(
            "close-report",
            "Close a report",
            [Argument::integer("number", 1, i64::MAX)],
            |c| Ok(Ask::CloseReport(small(c, "number")?)),
        );
        out.push(needs(close, "moderation.view"));
        out.push(command(
            "restrictions",
            "What you may not do, why and for how long",
            [],
            |_| Ok(Ask::Show(Place::Restrictions)),
        ));
        let number = || Argument::integer("number", 1, i64::MAX);
        out.push(command(
            "appeal",
            "Ask the operators to look at a restriction again",
            [number(), Argument::text("text")],
            |c| Ok(Ask::Appeal(small(c, "number")?, c.text("text")?.into())),
        ));
        let decide = command(
            "decide",
            "Lift or keep a restriction after an appeal",
            [
                number(),
                Argument::one_of("what", &["lift", "keep"]),
                Argument::text("reason"),
            ],
            |c| {
                let lift = c.text("what")? == "lift";
                let reason = c.text("reason")?.into();
                Ok(Ask::Decide(small(c, "number")?, lift, reason))
            },
        );
        out.push(needs(decide, "moderation.view"));
        let sanction = command(
            "sanction",
            "Stop a player from speaking or trading",
            [
                kind(),
                player(),
                Argument::duration("time", 30 * 86_400_000),
                Argument::text("reason"),
            ],
            move |c| {
                Ok(Ask::Sanction(
                    parse(c)?,
                    c.text("player")?.into(),
                    Some(c.duration("time")?),
                    c.text("reason")?.into(),
                ))
            },
        );
        out.push(needs(sanction, "moderation.mute"));
        let pardon = command(
            "pardon",
            "End a sanction early",
            [kind(), player(), Argument::text("reason")],
            move |c| {
                Ok(Ask::Pardon(
                    parse(c)?,
                    c.text("player")?.into(),
                    c.text("reason")?.into(),
                ))
            },
        );
        out.push(needs(pardon, "moderation.mute"));
    }
    if features.market {
        let void = command(
            "void-auction",
            "End an auction and return everything",
            [Argument::word("id")],
            |c| Ok(Ask::Void(c.text("id")?.into())),
        );
        out.push(needs(void, VOID));
    }
    let fill = command(
        "fill",
        "Fill or clear a rectangle using your bag",
        [
            Argument::one_of("block", &["dirt", "rock", "air"]),
            Argument::position("from"),
            Argument::position("to"),
        ],
        |c| {
            let block = match c.text("block")? {
                "dirt" => Some(2),
                "rock" => Some(10),
                _ => None,
            };
            Ok(Ask::Fill(block, c.position("from")?, c.position("to")?))
        },
    );
    out.push(needs(fill, FILL));
    out
}

/// Writes down what the ledger knows about vaults and the record of guilds does not.
async fn note_vaults(groups: &mut Groups, ledger: &ledger::Ledger) -> bool {
    let guilds = groups.list(crate::social::GroupKind::Guild);
    let serials: Vec<u64> = guilds.into_iter().map(|(_, g)| g.serial()).collect();
    let mut new = false;
    for serial in serials {
        for (container, entry) in ledger.vault_receipts_of(serial).await {
            new |= groups.record_vault_by_serial(serial, container, entry);
        }
    }
    new
}

impl Hub {
    pub fn are_friends(&self, a: AccountId, b: AccountId) -> bool {
        self.relations.newest().are_friends(a, b)
    }
    pub fn friends(&self, of: AccountId) -> usize {
        self.relations.newest().friends(of).count()
    }
    pub fn new(features: Features) -> ComfortResult<Self> {
        let mut commands = Commands::new(256);
        commands.register(command(
            "help",
            "What you can type",
            [Argument::text("command").optional()],
            |c| Ok(Ask::Help(c.try_text("command").unwrap_or("").into())),
        ))?;
        commands.register(command(
            "profile",
            "Show yourself or a player in this world",
            [Argument::word("player").optional()],
            |c| Ok(Ask::Profile(c.try_text("player").unwrap_or("").into())),
        ))?;
        commands.register(command(
            "find",
            "Look for items and buy them",
            [Argument::text("name").optional()],
            |c| {
                let name = c.try_text("name").unwrap_or("").to_owned();
                Ok(Ask::Show(Place::Items(name, 0, None)))
            },
        ))?;
        commands.register(command("fish", "Sell the fish that you caught", [], |_| {
            Ok(Ask::Show(Place::Fish(false)))
        }))?;
        commands.register(command("pets", "Your battle pets", [], |_| {
            Ok(Ask::Show(Place::Pets(Page::Team)))
        }))?;
        commands.register(
            command(
                "petbattle",
                "Fight a player in this world with your pets",
                [Argument::word("player")],
                |c| {
                    let name = c.text("player")?.into();
                    Ok(Ask::Show(Place::Pets(Page::Duel(name))))
                },
            )
            .alias("pb"),
        )?;
        commands.register(
            command(
                "diary",
                "Splice recipes you have discovered",
                [Argument::text("name").optional()],
                |c| {
                    let name = c.try_text("name").unwrap_or("").to_owned();
                    Ok(Ask::Show(Place::Diary(name, 0)))
                },
            )
            .alias("splices"),
        )?;
        commands.register(
            command("wardrobe", "Clothes to wear", [], |_| {
                Ok(Ask::Show(Place::Wardrobe(0, None)))
            })
            .alias("clothes"),
        )?;
        essential_commands()
            .into_iter()
            .try_for_each(|c| commands.register(c))?;
        commands.register(world_commands())?;
        if features.social {
            social_commands()
                .into_iter()
                .try_for_each(|c| commands.register(c))?;
        }
        if features.market {
            market_commands()
                .into_iter()
                .try_for_each(|c| commands.register(c))?;
        }
        staff_commands(features)
            .into_iter()
            .try_for_each(|c| commands.register(c))?;
        let mut permissions = Permissions::default();
        RoleBuilder::new(OPERATOR)
            .allow("moderation.*")
            .allow(VOID)
            .allow(FILL)
            .allow(GUILD_SETTLE)
            .allow(super::events::PLAN)
            .define(&mut permissions)?;
        let mut chat = Chat::new(WordFilter::default())?;
        chat.slow_mode(&Channel::Global, GLOBAL_SLOW_MS);
        Ok(Self {
            features,
            counts: Counts::default(),
            commands,
            chat,
            relations: Document::default(),
            moderation: Document::default(),
            looks: Document::default(),
            kennels: Document::default(),
            visits: Default::default(),
            standings: Progress::default(),
            progress: Document::default(),
            progress_due: None,
            mailings: Vec::new(),
            mailed: BTreeMap::new(),
            quests: QuestLogs::default(),
            quest_logs: Document::default(),
            quests_due: None,
            feats: Default::default(),
            feat_logs: Document::default(),
            feats_due: None,
            earning: BTreeSet::new(),
            diaries: Default::default(),
            diary_logs: Document::default(),
            diaries_due: None,
            claiming: BTreeSet::new(),
            #[cfg(test)]
            cues: Vec::new(),
            next_purge: 0,
            groups: Document::default(),
            league: GuildLeague::default(),
            league_log: Document::default(),
            league_due: None,
            vaults_due: None,
            claiming_guild: BTreeSet::new(),
            calendar: Calendar::default(),
            calendar_log: Document::default(),
            calendar_due: None,
            packs: Packs::default(),
            claiming_event: BTreeSet::new(),
            event_weather: None,
            vault_seq: 0,
            contrib_seq: 0,
            permissions,
            transfers: BTreeMap::new(),
            deals: BTreeMap::new(),
            queue: VecDeque::new(),
            heard_from: BTreeMap::new(),
            meals: BTreeMap::new(),
            effects: BTreeMap::new(),
            lines: BTreeMap::new(),
            fights: Default::default(),
            codes: super::codes::Codes::none()?,
            announce: Default::default(),
            community: None,
            guesses: Default::default(),
            guard: crate::security::Guard::new(crate::security::Mode::Observe, 6.0, 40, 100)?,
            since: Instant::now(),
        })
    }
    pub(super) fn sight(&self) -> Sight {
        Sight {
            items: false,
            social: self.features.social,
            market: self.features.market,
        }
    }
    /// Open reports, for those who may read them.
    pub(super) fn reports(
        &self,
        account: AccountId,
        now: u64,
    ) -> ComfortResult<Vec<&crate::social::Report>> {
        let all = &self.moderation;
        let open = all.open_reports(&self.permissions, account, now)?;
        Ok(open.into_iter().collect())
    }
    pub(super) fn restrictions(
        &self,
        account: AccountId,
        now: u64,
    ) -> Vec<&crate::social::Sanction> {
        self.moderation.restrictions(account, now)
    }
    /// Appeals without a decision, for those who may read them.
    pub(super) fn appeals(
        &self,
        account: AccountId,
        now: u64,
    ) -> ComfortResult<Vec<(&crate::social::Sanction, &crate::social::Appeal)>> {
        let all = &self.moderation;
        all.open_appeals(&self.permissions, account, now)
    }
    pub(super) fn may_trade(&self, account: AccountId, now: u64) -> ComfortResult<()> {
        let kind = SanctionKind::TradeRestriction;
        match self.moderation.active(account, kind, now) {
            Some(_) => Err(ComfortError::forbidden("you may not trade at the moment")),
            None => Ok(()),
        }
    }
    /// Whoever may not speak may not write on signs either.
    pub(super) fn may_write(&self, account: AccountId, now: u64) -> ComfortResult<()> {
        match self.moderation.active(account, SanctionKind::Mute, now) {
            Some(_) => Err(ComfortError::forbidden("You may not write at the moment.")),
            None => Ok(()),
        }
    }
    pub async fn load(&mut self, ledger: &ledger::Ledger) -> ComfortResult<()> {
        let (relations, version) = ledger.relations().await?;
        self.relations = Document::new(relations, version);
        let (mut groups, version) = ledger.groups().await?;
        let noted = note_vaults(&mut groups, ledger).await;
        self.groups = Document::new(groups.clone(), version);
        if noted {
            let _ = self.groups.change(groups, Follow::default());
        }
        let (mut league, version) = ledger.guild_league().await?;
        self.league_log = Document::new(league.clone(), version);
        for r in ledger.contribution_receipts(league.active.floor).await {
            let (gid, name) = match self.groups.newest().find_by_serial(r.guild_serial) {
                Some((id, g)) => (Some(id.clone()), g.name.clone()),
                None => (None, format!("Guild #{}", r.guild_serial)),
            };
            let (serial, by) = (r.guild_serial, r.account);
            let new = league.reconcile_receipt(serial, gid, name, by, r.points, r.at, r.receipt);
            if new.is_some() {
                self.league_due = Some(Instant::now());
            }
        }
        self.league = league;
        let (moderation, version) = ledger.moderation().await?;
        self.moderation = Document::new(moderation, version);
        let (looks, version) = ledger.looks().await?;
        self.looks = Document::new(looks, version);
        let (kennels, version) = ledger.kennels().await?;
        self.kennels = Document::new(kennels, version);
        let (quests, version) = ledger.quests().await?;
        self.quests = quests.clone();
        self.quest_logs = Document::new(quests, version);
        let (feats, version) = ledger.feats().await?;
        self.feats = feats.clone();
        self.feat_logs = Document::new(feats, version);
        let (calendar, version) = ledger.calendar().await?;
        calendar.check()?;
        self.calendar_log = Document::new(calendar.clone(), version);
        self.calendar = calendar;
        let (mut diaries, version) = ledger.diaries().await?;
        let stored_diaries = diaries.clone();
        let mut recovered = false;
        for (by, seed, parents) in ledger.splices().await {
            recovered |= diaries.note(by, seed, parents);
        }
        self.diaries = diaries;
        self.diary_logs = Document::new(stored_diaries, version);
        if recovered {
            self.diaries_due = Some(Instant::now());
        }
        let (progress, version) = ledger.progress_of_all().await?;
        self.standings = progress.clone();
        self.progress = Document::new(progress, version);
        // Whoever paid for an announcement that never went out.
        ledger.return_aside().await?;
        Ok(())
    }
    pub fn add_operator(&mut self, account: AccountId) -> ComfortResult<()> {
        let role = crate::base::DefId::parse(OPERATOR)?;
        self.permissions.assign_role(None, account, &role, None, 0)
    }
    pub(super) fn may_settle_guild(&self, account: AccountId, now: u64) -> bool {
        let Ok(perm) = PermissionId::parse(GUILD_SETTLE) else {
            return false;
        };
        self.permissions
            .inspect(account, &perm, &Scope::Global, now)
            .allowed()
    }
    /// Uses the time of day, because bans outlive the process.
    pub fn banned(&self, account: AccountId, now: u64) -> bool {
        let ban = SanctionKind::Ban;
        self.moderation.active(account, ban, now).is_some()
    }
    pub fn push(&mut self, slots: u64, packet: Vec<u8>) {
        // Longer packets would stop the helper. All of ours are far shorter.
        if slots == 0 || packet.len() < 60 || Self::is_long(&packet) {
            return;
        }
        // The helper takes any other kind for damage and stops, and the server with it.
        if !SHARED_KINDS.contains(&packet[4]) {
            debug_assert!(false, "packet kind {}", packet[4]);
            self.counts.dropped += 1;
            return;
        }
        if self.queue.len() >= MAX_QUEUE {
            self.queue.pop_front();
            self.counts.dropped += 1;
        }
        self.queue.push_back((slots, packet));
    }
    /// Whether the helper takes a packet only for a single client. It stops at a bundle of
    /// packets in a short frame, however small the bundle is.
    fn is_long(packet: &[u8]) -> bool {
        packet.len() > 512 || packet.first() != Some(&4)
    }
    /// An answer that comes later than the reply to the request. May have any size.
    pub fn answer(&mut self, slot: usize, packet: Arc<[u8]>) {
        if !Self::is_long(&packet) {
            return self.push(1 << slot, packet.to_vec());
        }
        self.queue.push_back((1 << slot, packet.to_vec()));
    }
    /// Moves waiting pushes into the frames of the current event.
    pub fn drain(&mut self, frames: &mut observers::Frames) {
        while usize::from(frames.count) < MAX_FRAMES {
            let Some((slots, packet)) = self.queue.pop_front() else {
                return;
            };
            match Self::is_long(&packet) {
                true => frames.push_large(slots.trailing_zeros() as usize, &packet),
                false => frames.push(slots, &packet),
            }
        }
    }
    /// Pushes for a slot must not reach the next player using it.
    pub fn disconnect(&mut self, slot: usize, account: Option<AccountId>) {
        for (slots, _) in &mut self.queue {
            *slots &= !(1 << slot);
        }
        self.queue.retain(|(slots, _)| *slots != 0);
        if let Some(account) = account {
            self.fights.forget(account);
            self.deals
                .retain(|by, d| *by != account && d.with != account);
        }
    }
    #[cfg(test)]
    pub(super) fn take_for(&mut self, slot: usize) -> String {
        let mine = |(to, p): &(u64, Vec<u8>)| (to & (1 << slot) != 0).then(|| p.clone());
        let bytes: Vec<u8> = self.queue.iter().filter_map(mine).flatten().collect();
        for (to, _) in &mut self.queue {
            *to &= !(1 << slot);
        }
        self.queue.retain(|(to, _)| *to != 0);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Limits must not end when a player leaves and enters again, which changes the
/// engine's player ID. The account does not change.
fn speaker(account: AccountId) -> PlayerId {
    PlayerId::new(account.get()).expect("accounts are nonzero")
}

pub(super) fn person(name: &str) -> String {
    escape_native(name)
}

/// Longest reply that fits a pushed packet.
fn console(text: &str) -> Vec<u8> {
    let cut: String = text.chars().filter(char::is_ascii).take(380).collect();
    logon::console(&cut)
}

impl Connections {
    pub(super) fn slot_of(&self, account: AccountId) -> Option<usize> {
        self.writers.iter().position(|w| *w == Some(account))
    }
    /// Ends every session, unused ticket and pending handoff of a banned account.
    /// The connection is closed with the next simulation step.
    pub(super) fn enforce_ban(&mut self, account: AccountId, now: u64) {
        if !self.hub.banned(account, now) {
            return;
        }
        self.revoke(account);
        self.hub.transfers.remove(&account);
    }
    /// Deletes moderation records past their retention, at start and then hourly.
    pub(super) fn purge_step(&mut self, now: u64) {
        let hub = &mut self.hub;
        if now < hub.next_purge {
            return;
        }
        hub.next_purge = now.saturating_add(PURGE_EVERY_MS);
        let mut next = hub.moderation.newest().clone();
        // If this cannot be stored, the next round does it.
        if next.purge(now, KEEP_REPORTS_MS, KEEP_SANCTIONS_MS) > 0
            && hub.moderation.change(next, Follow::default()).is_err()
        {
            eprintln!("qa moderation purge failed");
        }
    }
    pub(super) fn tell(&mut self, account: AccountId, text: &str) {
        if let Some(i) = self.slot_of(account) {
            self.hub.push(1 << i, console(text));
        }
    }
    pub(super) fn here(&self, state: &EngineState, slot: usize) -> Option<(PlayerId, WorldId)> {
        let id = self.gate.player_id(self.peers[slot]?)?;
        Some((id, state.players.get(&id)?.world_id.clone()))
    }
    /// Every player in a world, with the connection slot.
    fn online(&self, state: &EngineState) -> Vec<(usize, Recipient)> {
        let find = |i: usize| {
            let account = self.writers[i]?;
            let (player, world) = self.here(state, i)?;
            let body = &state.players[&player].body;
            Some((
                i,
                Recipient {
                    player: speaker(account),
                    account,
                    language: crate::text::Language::parse("en").ok()?,
                    location: Some(Location {
                        world,
                        position: crate::base::Vec2::new(body.x, body.y),
                    }),
                },
            ))
        };
        (0..LIMIT).filter_map(find).collect()
    }
    /// Sends a packet to every player in a world.
    pub(super) fn show(&mut self, state: &EngineState, world: &WorldId, packet: &[u8]) {
        let mask = self
            .online(state)
            .iter()
            .filter(|(_, r)| r.location.as_ref().is_some_and(|l| l.world == *world))
            .fold(0u64, |mask, (i, _)| mask | 1 << i);
        self.hub.push(mask, packet.to_vec());
    }
    pub(super) fn name_of(&self, slot: usize) -> String {
        person(self.native_names[slot].as_deref().unwrap_or("Someone"))
    }

    /// Makes the engine's copy and the client agree with the ledger.
    pub(super) async fn refresh(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
    ) -> ComfortResult<()> {
        if let Some((i, frame)) = self.sync(state, account).await? {
            self.hub.push(1 << i, frame);
            let credits = self.shops[i].credits;
            self.hub.push(1 << i, logon::credits(credits));
        }
        Ok(())
    }
    /// Makes only the engine's copy agree. Returns the slot and the packet with the
    /// bag, which the client may get once everything in it is stored.
    pub(super) async fn sync(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
    ) -> ComfortResult<Option<(usize, Vec<u8>)>> {
        let Some(i) = self.slot_of(account) else {
            return Ok(None);
        };
        let (bag, credits, history) = self.ledger.bag(account).await?;
        let Some((player, _)) = self.here(state, i) else {
            return Ok(None);
        };
        let actor = state.players.get_mut(&player).expect("found above");
        // Everything that either side has, except for the tools that nobody can lose.
        let held = actor.inventory.slots().iter().flatten();
        let mut kinds: BTreeSet<u16> = held.map(|s| s.item_id.get() as u16).collect();
        kinds.extend(bag.iter().map(|(raw, _)| *raw));
        for raw in kinds.into_iter().filter(|raw| !matches!(raw, 18 | 32)) {
            let item = ItemId::new(raw.into()).expect("nonzero");
            let want = bag.iter().find(|(id, _)| *id == raw).map_or(0, |(_, n)| *n);
            let have = u16::try_from(actor.inventory.count_of(item)).unwrap_or(u16::MAX);
            if want > have {
                actor.inventory.try_add(&state.items, item, want - have)?;
            } else if have > want {
                actor.inventory.try_remove(item, have - want)?;
            }
        }
        let frame = logon::inventory_frame(&actor.inventory)?;
        self.shops[i].credits = credits;
        self.shops[i].history = history;
        self.undress(state, i);
        Ok(Some((i, frame)))
    }

    /// Settles due auctions. Called with every simulation step.
    pub(super) async fn market_step(&mut self, state: &mut EngineState) {
        if !self.hub.features.market {
            return;
        }
        for notice in self.ledger.market_tick().await {
            self.hub.counts.market += 1;
            self.tell(notice.account, &notice.text);
            if self.refresh(state, notice.account).await.is_err() {
                eprintln!("qa inventory refresh failed");
            }
        }
    }

    /// Handles a line typed by the player in this slot. Refusals are answers, not
    /// reasons to disconnect.
    pub(super) async fn typed(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        line: &str,
        now: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        if self.here(state, slot).is_none() {
            return Ok(Arc::from([]));
        }
        // As in the original game, the name can follow at once.
        let direct = line
            .strip_prefix("/trade ")
            .map(str::trim_start)
            .filter(|rest| {
                let word = rest.split(' ').next().unwrap_or_default();
                !rest.is_empty() && !["with", "give", "accept", "cancel"].contains(&word)
            });
        let direct = direct.map(|name| format!("/trade with {name}"));
        let line = direct.as_deref().unwrap_or(line);
        let line = match line.trim_end() {
            "/mail" => "/mail list",
            "/guild" => "/guild info",
            "/guild vault" => "/guild vault view",
            _ => line,
        };
        let result = if line.starts_with('/') {
            self.hub.counts.commands += 1;
            let actor = Actor::Player {
                player: speaker(account),
                account,
            };
            let permissions = &self.hub.permissions;
            let env = Environment {
                directory: &NoDirectory,
                authorize: &|_, p| {
                    permissions
                        .inspect(account, p, &Scope::Global, now)
                        .allowed()
                },
                now,
            };
            let mut intents = Vec::new();
            match self.hub.commands.execute(&mut intents, &env, actor, line) {
                Err(error) => Err(error),
                Ok(_) => match intents.pop() {
                    Some(Ask::Help(path)) => {
                        self.hub
                            .commands
                            .help(&env, actor, &path)
                            .and_then(|lines| {
                                let place = Place::Commands(lines);
                                // Needs no names, so it is never asked for again.
                                Ok(Reply::Page(Box::new(menus::plain(&place)?)))
                            })
                    }
                    Some(intent) => {
                        self.carry_out(store, state, slot, account, intent, now)
                            .await
                    }
                    None => say(""),
                },
            }
        } else if self.hub.features.social {
            self.speak(state, slot, account, (&Channel::World, false), line, now)
        } else {
            return Ok(Arc::from([]));
        };
        Ok(self.reply(slot, result))
    }

    /// Handles a command without names first. If one is missing, nothing has changed, and
    /// the command is handled again once it is known.
    pub(super) async fn carry_out(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        intent: Ask,
        now: u64,
    ) -> ComfortResult<Reply> {
        let (names, ask) = (Names::default(), intent.clone());
        let result = self
            .perform(&names, state, slot, account, intent, now)
            .await;
        match names.missing() {
            None => result,
            Some(wanted) => self
                .ask_later(store, state, slot, account, ask, wanted)
                .and_then(|()| say("")),
        }
    }

    pub(super) fn reply(&mut self, slot: usize, result: ComfortResult<Reply>) -> Arc<[u8]> {
        let result = match result {
            Ok(Reply::Page(sheet)) => self.turn_to(slot, *sheet).map(Reply::Raw),
            other => other,
        };
        match result {
            Ok(Reply::Raw(packet)) => packet,
            Ok(Reply::Page(_)) => Arc::from([]),
            Ok(Reply::Line(text)) if text.is_empty() => Arc::from([]),
            Ok(Reply::Line(text)) => console(&text).into(),
            Err(error) => {
                self.hub.counts.refused += 1;
                let text = match error.kind() {
                    ErrorKind::Storage | ErrorKind::Internal => {
                        "That could not be saved. Try later."
                    }
                    _ => error.message(),
                };
                console(&escape_native(text)).into()
            }
        }
    }

    pub(super) fn speak(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        (channel, emote): (&Channel, bool),
        text: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let slots = self.online(state);
        let online: Vec<_> = slots.iter().map(|(_, r)| r.clone()).collect();
        let hub = &mut self.hub;
        let context = ChatContext {
            permissions: &hub.permissions,
            moderation: &hub.moderation,
            relations: &hub.relations,
            groups: &hub.groups,
            online: &online,
            now,
        };
        let spoken = hub.chat.speak(&context, speaker(account), channel, text)?;
        let mask = slots
            .iter()
            .filter(|(_, r)| spoken.audience.includes(r, &hub.permissions, now))
            .fold(0u64, |mask, (i, _)| mask | 1 << i);
        hub.counts.messages += 1;
        let tag = match channel {
            Channel::Global => "[all] ",
            Channel::Private(_) => "[private] ",
            Channel::Group(_) => "[guild] ",
            _ => "",
        };
        let crate::messages::Content::Text(words) = &spoken.message.content else {
            return Err(ComfortError::internal("chat without text"));
        };
        let name = self.name_of(slot);
        let line = match emote {
            true => format!("* {name} {}", words.native()),
            false => format!("{tag}{name}: {}", words.native()),
        };
        self.hub.push(mask, console(&line));
        say("")
    }

    fn whisper(
        &mut self,
        state: &EngineState,
        slot: usize,
        (from, to): (AccountId, AccountId),
        text: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let offline = || ComfortError::not_found("this player is not in a world");
        self.slot_of(to).ok_or_else(offline)?;
        if to == from {
            return Err(ComfortError::validation("that is you"));
        }
        let channel = Channel::Private(speaker(to));
        let reply = self.speak(state, slot, from, (&channel, false), text, now)?;
        if !self.hub.relations.newest().ignores(to, from) {
            self.hub.heard_from.insert(to, from);
        }
        Ok(reply)
    }

    /// Changes a world for `actor`. `account` gets the answer in `then` once the
    /// change is stored, which is also when the rest of `then` happens.
    async fn policy(
        &mut self,
        account: AccountId,
        actor: AccountId,
        change: Policy,
        then: Rights,
    ) -> ComfortResult<Reply> {
        let ledger = &self.ledger;
        let world = &then.world;
        let (record, ticket) = ledger.manage_later(actor, world, change).await?;
        self.hub.counts.policy += 1;
        eprintln!(
            "qa policy world={world} number={} actor={}",
            record.number,
            actor.get()
        );
        self.unconfirmed.push(Unconfirmed {
            ticket,
            account,
            change: Change::Rights(then),
        });
        say("")
    }

    /// Handles a command. Names must be asked for before anything is changed.
    pub(super) async fn perform(
        &mut self,
        names: &Names,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        intent: Ask,
        now: u64,
    ) -> ComfortResult<Reply> {
        let (_, world) = self
            .here(state, slot)
            .ok_or_else(|| ComfortError::not_found("player"))?;
        let then = |tell, answer: String| Rights {
            world: world.clone(),
            listed: None,
            owner: None,
            tell,
            answer,
        };
        use self::Ask::*;
        match intent {
            Help(_) => say(""),
            Profile(name) => {
                let own = self.native_names[slot].clone().unwrap_or_default();
                let name = if name.is_empty() { own } else { name };
                self.show_profile(state, slot, &name).await?;
                say("")
            }
            World if self.land(&world).await?.access.owner().is_none() => {
                say("Nobody owns this world. Everyone may build here.")
            }
            World => {
                let place = Place::World;
                let sheet = self.sheet(names, state, slot, account, &place, now);
                Ok(Reply::Page(Box::new(sheet.await?)))
            }
            Show(place) => {
                let bag = self.for_sale(state, slot);
                let mail = self
                    .mail_page(names, bag.clone(), account, &place, now)
                    .await;
                if let Some(sheet) = mail {
                    return Ok(Reply::Page(Box::new(sheet?)));
                }
                if let Some(sheet) = self.guild_page(names, bag, account, &place, now).await {
                    return Ok(Reply::Page(Box::new(sheet?)));
                }
                if let Some(sheet) = self.wares(state, slot, account, &place).await? {
                    return Ok(Reply::Page(Box::new(sheet)));
                }
                let sheet = self.sheet(names, state, slot, account, &place, now);
                Ok(Reply::Page(Box::new(sheet.await?)))
            }
            Warp(_) | GoHome | SetHome | Respawn | Time | Stats | Kick(_) | Pull(_) => {
                self.essential(state, slot, account, intent, now).await
            }
            Persona(wish) => self.wish(state, slot, account, wish),
            Redeem(code) => self.redeem(account, &code, now).await,
            Announcement(text) => self.announcement(account, &text, now),
            Announce(text) => self.announce(state, slot, account, &text, now).await,
            Unannounce => self.unannounce(account).await,
            Outfit(name) => self.wear_outfit(state, slot, account, &name),
            Mail(errand) => {
                self.run_errand(names, state, slot, account, errand, now)
                    .await
            }
            Guild(act) => {
                self.act_on_guild(names, state, slot, account, act, now)
                    .await
            }
            Event(act) => self.act_on_event(account, act, ledger::now_ms()).await,
            Mission(act, id) => {
                let done = self
                    .act_on_mission(account, act, &id, ledger::now_ms())
                    .await?;
                match act {
                    super::missions::Act::Claim => Ok(done),
                    _ => {
                        if let Reply::Line(text) = done {
                            self.tell(account, &text);
                        }
                        let page = self.missions_page(account, ledger::now_ms())?;
                        Ok(Reply::Page(Box::new(page)))
                    }
                }
            }
            Exclude(name) => {
                let (target, name) = names.account(&name)?;
                let change = AccessChange::SetLevel {
                    target,
                    level: Access::None,
                };
                let then = then(None, format!("{name} can no longer enter {world}."));
                let reply = self
                    .policy(account, account, Policy::Access(change), then)
                    .await?;
                self.turn_out(state, target, &world)?;
                Ok(reply)
            }
            Role(name, level) => {
                let (target, name) = names.account(&name)?;
                let change = AccessChange::SetLevel { target, level };
                let note = format!("You are now {} in {world}.", level.role());
                let answer = format!("{name} is now {}.", level.role());
                let then = then(Some((target, note)), answer);
                self.policy(account, account, Policy::Access(change), then)
                    .await
            }
            Unlist(name) => {
                let (target, name) = names.account(&name)?;
                let change = AccessChange::Remove { target };
                let note = format!("You no longer have a role in {world}.");
                let answer = format!("{name} was taken off the list.");
                let then = then(Some((target, note)), answer);
                self.policy(account, account, Policy::Access(change), then)
                    .await
            }
            Right(name, action, allowed) => {
                let (target, name) = names.account(&name)?;
                let change = AccessChange::SetRight {
                    target,
                    action,
                    allowed,
                };
                let note = format!("Your rights in {world} have changed.");
                let how = match allowed {
                    Some(true) => "allowed for",
                    Some(false) => "denied to",
                    None => "back to the role of",
                };
                let answer = format!("{} is {how} {name}.", action.name());
                let then = then(Some((target, note)), answer);
                self.policy(account, account, Policy::Access(change), then)
                    .await
            }
            Open(open) => {
                let level = if open { Access::Build } else { Access::Visit };
                let change = AccessChange::SetPublic { level };
                let answer = match open {
                    true => "Everyone may build here now.",
                    false => "Only listed players may build here now.",
                };
                let then = then(None, answer.into());
                self.policy(account, account, Policy::Access(change), then)
                    .await
            }
            Limit(_) | Listed(_) => {
                let land = self.land(&world).await?;
                let settings = match intent {
                    Limit(max_players) => WorldSettings {
                        max_players,
                        ..land.settings
                    },
                    _ => WorldSettings {
                        listed: intent == Listed(true),
                        ..land.settings
                    },
                };
                let then = Rights {
                    listed: Some(settings.listed),
                    ..then(None, "World settings saved.".into())
                };
                self.policy(account, account, Policy::Settings(settings), then)
                    .await
            }
            Transfer(name) => {
                let (to, name) = names.account(&name)?;
                if self.land(&world).await?.access.owner() != Some(account) {
                    return Err(ComfortError::forbidden("only the owner can do this"));
                }
                if to == account {
                    return Err(ComfortError::validation("you already own this world"));
                }
                if self.slot_of(to).is_none() {
                    return Err(ComfortError::not_found("this player is not in a world"));
                }
                self.hub.transfers.retain(|_, (_, _, until)| *until > now);
                self.hub
                    .transfers
                    .insert(to, (world.clone(), account, now + OFFER_MS));
                let from = self.name_of(slot);
                self.tell(
                    to,
                    &format!("{from} offers you {world}. Type /world accept within a minute."),
                );
                if let Some(i) = self.slot_of(to) {
                    self.show_offer(i, menus::plain(&Place::Offered(world, from)));
                }
                say(format!(
                    "{name} has a minute to accept. You will lose all rights here."
                ))
            }
            Accept => {
                let offer = self.hub.transfers.remove(&account);
                let (id, from, _) = offer
                    .filter(|(_, _, until)| *until > now)
                    .ok_or_else(|| ComfortError::not_found("nobody offers you a world"))?;
                if !self.directory.may_own_more(account) {
                    return Err(ComfortError::limit_exceeded("you own too many worlds"));
                }
                // The directory does not count a world until that is stored.
                let taking = |u: &Unconfirmed| matches!(&u.change, Change::Rights(r) if r.owner == Some(account));
                if self.unconfirmed.iter().any(taking) {
                    return Err(ComfortError::conflict("wait until the last world is yours"));
                }
                // Fails if the other side is no longer the owner.
                let change = AccessChange::Transfer { to: account };
                let then = Rights {
                    listed: None,
                    owner: Some(account),
                    tell: Some((from, format!("{id} has a new owner."))),
                    answer: format!("You own {id} now."),
                    world: id,
                };
                self.policy(account, from, Policy::Access(change), then)
                    .await
            }
            Global(text) => self.speak(state, slot, account, (&Channel::Global, false), &text, now),
            Whisper(name, text) => {
                let (to, _) = names.account(&name)?;
                self.whisper(state, slot, (account, to), &text, now)
            }
            Answer(text) => {
                let to = self.hub.heard_from.get(&account).copied();
                let nobody = || ComfortError::not_found("nobody has written to you");
                self.whisper(state, slot, (account, to.ok_or_else(nobody)?), &text, now)
            }
            Emote(text) => {
                let channel = (&Channel::World, true);
                self.speak(state, slot, account, channel, &text, now)
            }
            Ignore(..) | Friend(..) => self.relate(names, slot, account, intent).await,
            Report(..) | CloseReport(_) | Appeal(..) | Decide(..) | Sanction(..) | Pardon(..) => {
                self.moderate(names, account, intent, now).await
            }
            Void(id) => {
                let ledger = &self.ledger;
                for who in ledger.auction_void(&id).await? {
                    self.tell(who, &format!("An operator ended auction {id}."));
                    self.refresh(state, who).await?;
                }
                eprintln!("qa auction {id} voided by {}", account.get());
                say(format!("Auction {id} ended, everything was returned."))
            }
            Fill(block, a, b) => self.fill(state, account, &world, block, (a, b)).await,
            _ => {
                self.hub.may_trade(account, now)?;
                self.deal(names, state, slot, account, intent).await
            }
        }
    }

    async fn fill(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        world: &WorldId,
        block: Option<u16>,
        (a, b): (TilePos, TilePos),
    ) -> ComfortResult<Reply> {
        let ledger = &self.ledger;
        let side = |a: i32, b: i32| a.abs_diff(b).saturating_add(1).min(u16::MAX.into()) as u16;
        let start = TilePos::new(a.x.min(b.x), a.y.min(b.y));
        let rect = TileRect::new(start, side(a.x, b.x).into(), side(a.y, b.y).into());
        let live = state
            .worlds
            .get(world)
            .ok_or_else(|| ComfortError::not_found("live world"))?;
        // The same exceptions as for single blocks.
        let keep = |x: u32, y: u32| {
            let entrance = x == live.width_tiles() / 2
                && live
                    .get_tile(x, y + 1)
                    .is_some_and(|t| t.fg_raw == terrain::EXIT);
            entrance
                || state
                    .players
                    .values()
                    .any(|p| p.world_id == *world && crate::building::overlaps(p.body, x, y))
        };
        let (changed, ticket) = ledger.fill_later(account, world, rect, block, keep).await?;
        let mut later = |change| {
            self.unconfirmed.push(Unconfirmed {
                ticket,
                account,
                change,
            })
        };
        later(Change::Answer(format!("{} tiles changed.", changed.len())));
        for (x, y, cell) in changed {
            later(Change::Tile {
                world: world.clone(),
                place: (x, y),
                frame: tools::tile_frame(x, y, cell, None),
                experience: 0,
                seen: Vec::new(),
            });
            let live = state.worlds.get_mut(world);
            live.ok_or_else(|| ComfortError::not_found("live world"))?
                .set_tile(x, y, cell)?;
        }
        // The client gets its bag together with the tiles.
        self.sync(state, account).await?;
        say("")
    }

    async fn moderate(
        &mut self,
        names: &Names,
        account: AccountId,
        intent: Ask,
        now: u64,
    ) -> ComfortResult<Reply> {
        // Changes are made on a copy and count once they are stored.
        let mut next = self.hub.moderation.newest().clone();
        let mut target_of_ban = None;
        let mut notice = None;
        let reply = match intent {
            Ask::Report(name, text) => {
                let (about, _) = names.account(&name)?;
                let id = next.report(account, about, &text, now)?;
                format!("Report {id} was sent to the operators.")
            }
            Ask::CloseReport(id) => {
                next.close_report(&self.hub.permissions, account, id, now)?;
                format!("Report {id} closed.")
            }
            Ask::Appeal(id, text) => {
                next.appeal(account, id, &text, now)?;
                "The operators will read it. There is one appeal for each restriction.".into()
            }
            Ask::Decide(id, lift, reason) => {
                let by = &self.hub.permissions;
                let target = next.decide(by, account, (id, lift), &reason, now)?;
                eprintln!(
                    "qa appeal target={} lift={lift} by={}",
                    target.get(),
                    account.get()
                );
                let done = if lift { "lifted" } else { "kept" };
                let reason = escape_native(&reason);
                let text = format!("Your appeal was read, the restriction is {done}: {reason}");
                notice = Some((target, text));
                format!("Restriction {id} {done}.")
            }
            Ask::Sanction(kind, name, ms, reason) => {
                let (target, name) = names.account(&name)?;
                if kind == SanctionKind::Ban {
                    target_of_ban = Some(target);
                }
                let until = ms.map(|ms| now.saturating_add(ms));
                next.sanction(
                    &self.hub.permissions,
                    Some(account),
                    target,
                    kind,
                    &reason,
                    until,
                    Vec::new(),
                    now,
                )?;
                let time = ms.map_or("good".into(), format::duration);
                eprintln!("qa sanction target={} by={}", target.get(), account.get());
                notice = Some((
                    target,
                    format!(
                        "An operator restricted you for {time}: {}",
                        escape_native(&reason)
                    ),
                ));
                match kind {
                    SanctionKind::Ban => format!("{name} is banned for {time}."),
                    _ => format!("{name} is restricted for {time}."),
                }
            }
            Ask::Pardon(kind, name, reason) => {
                let (target, name) = names.account(&name)?;
                next.pardon(&self.hub.permissions, account, target, kind, &reason, now)?;
                eprintln!("qa pardon target={} by={}", target.get(), account.get());
                notice = Some((target, "An operator lifted a restriction.".into()));
                format!("{name} is no longer restricted.")
            }
            _ => return say(""),
        };
        let then = Follow {
            account: Some(account),
            answer: reply,
            notice,
            ban: target_of_ban,
            now,
            ..Follow::default()
        };
        self.hub.moderation.change(next, then)?;
        say("")
    }

    /// Stores reports, sanctions and friendships beside the simulation, and tells
    /// players about what is stored by now. On shutdown it waits for all of it.
    pub(super) async fn save_records(&mut self, wait: bool) {
        self.mail_step(wait).await;
        // After an error nobody waits for what is tried again later.
        let mut failed = false;
        loop {
            let (hub, ledger) = (&mut self.hub, &self.ledger);
            let due = hub
                .progress_due
                .is_some_and(|at| wait || at <= Instant::now());
            if due && hub.progress.idle() {
                hub.progress_due = None;
                // The next change stores everything again if this one is lost.
                let _ = hub
                    .progress
                    .change(hub.standings.clone(), Follow::default());
            }
            let due = hub
                .quests_due
                .is_some_and(|at| wait || at <= Instant::now());
            if due && hub.quest_logs.idle() {
                hub.quests_due = None;
                let _ = hub.quest_logs.change(hub.quests.clone(), Follow::default());
            }
            let due = hub.feats_due.is_some_and(|at| wait || at <= Instant::now());
            if due && hub.feat_logs.idle() {
                hub.feats_due = None;
                let _ = hub.feat_logs.change(hub.feats.clone(), Follow::default());
            }
            let due = hub
                .diaries_due
                .is_some_and(|at| wait || at <= Instant::now());
            if due && hub.diary_logs.idle() {
                hub.diaries_due = None;
                let _ = hub
                    .diary_logs
                    .change(hub.diaries.clone(), Follow::default());
            }
            let due = hub
                .league_due
                .is_some_and(|at| wait || at <= Instant::now());
            if due && hub.league_log.idle() {
                hub.league_due = None;
                let now = hub.league.clone();
                if hub.league_log.change(now, Follow::default()).is_err() {
                    hub.league_due = Some(Instant::now() + super::guilds::RETRY);
                    failed = true;
                }
            }
            let due = hub
                .calendar_due
                .is_some_and(|at| wait || at <= Instant::now());
            if due && hub.calendar_log.idle() {
                hub.calendar_due = None;
                let now = hub.calendar.clone();
                if hub.calendar_log.change(now, Follow::default()).is_err() {
                    hub.calendar_due = Some(Instant::now() + super::guilds::RETRY);
                    failed = true;
                }
            }
            let due = hub.vaults_due.is_some_and(|at| at <= Instant::now());
            if due && hub.groups.idle() {
                hub.vaults_due = None;
                let mut next = hub.groups.newest().clone();
                if note_vaults(&mut next, ledger).await
                    && hub.groups.change(next, Follow::default()).is_err()
                {
                    hub.vaults_due = Some(Instant::now() + super::guilds::RETRY);
                }
            }
            let mut done = hub.moderation.step(ledger, wait).await;
            done.extend(hub.relations.step(ledger, wait).await);
            let groups = hub.groups.step(ledger, wait).await;
            if groups.iter().any(|(_, kept)| !kept) {
                hub.vaults_due = Some(Instant::now() + super::guilds::RETRY);
            }
            done.extend(groups);
            let league = hub.league_log.step(ledger, wait).await;
            if league.iter().any(|(_, kept)| !kept) {
                hub.league_due = Some(Instant::now() + super::guilds::RETRY);
                failed = true;
            }
            done.extend(league);
            let calendar = hub.calendar_log.step(ledger, wait).await;
            if calendar.iter().any(|(_, kept)| !kept) {
                hub.calendar_due = Some(Instant::now() + super::guilds::RETRY);
                failed = true;
            }
            done.extend(calendar);
            done.extend(hub.looks.step(ledger, wait).await);
            done.extend(hub.kennels.step(ledger, wait).await);
            done.extend(hub.progress.step(ledger, wait).await);
            done.extend(hub.quest_logs.step(ledger, wait).await);
            done.extend(hub.feat_logs.step(ledger, wait).await);
            done.extend(hub.diary_logs.step(ledger, wait).await);
            for (then, kept) in done {
                self.follow(then, kept);
            }
            let hub = &self.hub;
            // A record that was being written when its counts became due is written once more.
            let due = [
                hub.progress_due,
                hub.quests_due,
                hub.feats_due,
                hub.diaries_due,
                hub.league_due,
                hub.calendar_due,
            ];
            if !wait
                || (failed || due.iter().all(Option::is_none))
                    && hub.moderation.idle()
                    && hub.relations.idle()
                    && hub.groups.idle()
                    && hub.league_log.idle()
                    && hub.calendar_log.idle()
                    && hub.looks.idle()
                    && hub.kennels.idle()
                    && hub.progress.idle()
                    && hub.quest_logs.idle()
                    && hub.feat_logs.idle()
                    && hub.diary_logs.idle()
            {
                return;
            }
        }
    }
    pub(super) fn follow(&mut self, then: Follow, kept: bool) {
        // What is stored counts, whatever became of this change.
        if let Some(target) = then.ban {
            self.enforce_ban(target, then.now);
        }
        let Some(account) = then.account else {
            if !kept {
                eprintln!("qa upkeep of a record failed");
            }
            return;
        };
        if !kept {
            self.tell(account, "That could not be saved. Try later.");
            return;
        }
        if let Some((other, text)) = then.notice {
            self.tell(other, &text);
        }
        for (other, text) in then.notices {
            self.tell(other, &text);
        }
        if !then.answer.is_empty() {
            self.tell(account, &then.answer);
        }
    }

    pub(super) async fn land(&self, world: &WorldId) -> ComfortResult<ledger::Land> {
        let land = self.ledger.land(world).await;
        land.ok_or_else(|| ComfortError::not_found("stored world"))
    }

    async fn relate(
        &mut self,
        names: &Names,
        slot: usize,
        account: AccountId,
        intent: Ask,
    ) -> ComfortResult<Reply> {
        let (Ask::Ignore(name, _) | Ask::Friend(name, _)) = &intent else {
            return say("");
        };
        let (other, name) = names.account(name)?;
        let mut next = self.hub.relations.newest().clone();
        let mut notice = None;
        let reply = match intent {
            Ask::Ignore(_, true) => {
                next.ignore(account, other)?;
                format!("You no longer read {name}.")
            }
            Ask::Ignore(..) => {
                next.unignore(account, other);
                format!("You read {name} again.")
            }
            Ask::Friend(_, true) => {
                let friends = next.request(account, other)?;
                let me = self.name_of(slot);
                // Whoever ignores the sender is not told, and neither is the sender.
                if friends {
                    notice = Some(format!("{me} is your friend now."));
                } else if !next.ignores(other, account) {
                    notice = Some(format!("{me} asks to be your friend. Type /friend {me}."));
                }
                match friends {
                    true => format!("{name} is your friend now."),
                    false => format!("{name} was asked."),
                }
            }
            _ => {
                next.unfriend(account, other);
                next.decline(account, other);
                format!("{name} is not your friend.")
            }
        };
        let then = Follow {
            account: Some(account),
            answer: reply,
            notice: notice.map(|text| (other, text)),
            ..Follow::default()
        };
        if next == *self.hub.relations.newest() && self.hub.relations.idle() {
            self.follow(then, true);
        } else {
            self.hub.relations.change(next, then)?;
        }
        say("")
    }

    async fn deal(
        &mut self,
        names: &Names,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        intent: Ask,
    ) -> ComfortResult<Reply> {
        let ledger = &self.ledger;
        let (reply, other) = match intent {
            Ask::Auction(goods, minimum, ms) => {
                let id = ledger.auction_open(account, goods, minimum, ms).await?;
                let time = format::duration(ms);
                (format!("Auction {id} started, it ends in {time}."), None)
            }
            Ask::Bid(id, amount) => {
                let before = ledger.auction_bid(account, &id, amount).await?;
                let note = format!("You were outbid in auction {id}. Your gems are back.");
                (
                    format!("You lead auction {id} with {amount} gems."),
                    before.map(|who| (who, note)),
                )
            }
            Ask::CancelAuction(id) => {
                ledger.auction_cancel(account, &id).await?;
                (
                    format!("Auction {id} cancelled, your goods are back."),
                    None,
                )
            }
            Ask::Offer(goods, price, packs) => {
                let id = ledger.offer_open(account, goods, price, packs).await?;
                (format!("Offer {id} is listed."), None)
            }
            Ask::Buy(id, version, packs) => {
                let seller = ledger.offer_buy(account, &id, version, packs).await?;
                let note = format!("{packs} packs of your offer {id} were sold.");
                (format!("Bought {packs} packs."), Some((seller, note)))
            }
            Ask::Reprice(id, price) => {
                ledger.offer_reprice(account, &id, price).await?;
                (format!("Offer {id} now costs {price} gems."), None)
            }
            Ask::CloseOffer(id) => {
                ledger.offer_close(account, &id).await?;
                (format!("Offer {id} closed."), None)
            }
            Ask::Claim => {
                ledger.claim(account).await?;
                ("Everything that fits is in your bag.".into(), None)
            }
            other => return self.trade(names, state, slot, account, other).await,
        };
        self.hub.counts.market += 1;
        self.refresh(state, account).await?;
        if let Some((who, note)) = other {
            self.tell(who, &note);
            self.refresh(state, who).await?;
        }
        say(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::Dir;

    #[test]
    fn the_helper_knows_every_kind_that_is_sent_to_it() {
        let helper = include_str!("../../native/enet_host.c");
        let list = helper.split_once("kinds[] = {").unwrap().1;
        let list = list.split_once('}').unwrap().0.split(", ");
        let kinds: Vec<u8> = list.map(|k| k.parse().unwrap()).collect();
        assert_eq!(kinds, SHARED_KINDS);
    }
    use super::super::tests::connections;
    use super::*;
    use crate::base::AccountId;
    use crate::social::MAX_OPEN_REPORTS;
    use crate::storage::Version;

    fn account(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }

    /// Goes through the real table, so that a command added later is part of it.
    #[test]
    fn every_staff_command_is_missing_for_others_and_after_the_role_is_taken() {
        let features = Features {
            social: true,
            market: true,
        };
        let mut hub = Hub::new(features).unwrap();
        let account = AccountId::new(7).unwrap();
        let role = crate::base::DefId::parse(OPERATOR).unwrap();
        let staff: Vec<String> = hub
            .commands
            .guarded()
            .into_iter()
            .filter(|c| c.1)
            .map(|c| c.0)
            .collect();
        let mut sorted = staff.clone();
        sorted.sort();
        // A command that loses its permission by mistake is missing here.
        assert_eq!(sorted, STAFF);
        let mut now = 0;
        for holds in [false, true, false] {
            if holds {
                hub.add_operator(account).unwrap();
            } else if now > 0 {
                hub.permissions
                    .revoke_role(None, account, &role, now)
                    .unwrap();
            }
            let Hub {
                commands,
                permissions,
                ..
            } = &mut hub;
            let allows = |_: Actor, p: &PermissionId| {
                permissions.inspect(account, p, &Scope::Global, 0).allowed()
            };
            let env = |now| Environment {
                directory: &NoDirectory,
                authorize: &allows,
                now,
            };
            let actor = Actor::Player {
                player: speaker(account),
                account,
            };
            for path in &staff {
                // Without what it needs, with too much, and in capitals.
                for line in [
                    format!("/{path}"),
                    format!("/{path} 1 2 3 4 5 6"),
                    format!("/{}", path.to_uppercase()),
                ] {
                    now += 10_000;
                    let mut intents = Vec::new();
                    let result = commands.execute(&mut intents, &env(now), actor, &line);
                    let missing = result.is_err_and(|e| e.message().contains("unknown command"));
                    assert_eq!(missing, !holds, "{line}");
                    assert!(holds || intents.is_empty(), "{line}");
                }
                assert_eq!(
                    commands.help(&env(now), actor, path).is_ok(),
                    holds,
                    "help {path}"
                );
            }
        }
    }
    const STAFF: [&str; 16] = [
        "ban",
        "close-report",
        "decide",
        "event back",
        "event cancel",
        "event plan",
        "event use",
        "event zone",
        "fill",
        "guild settle",
        "pardon",
        "reports",
        "sanction",
        "tempban",
        "unban",
        "void-auction",
    ];

    const BAN: SanctionKind = SanctionKind::Ban;
    const NAMES: [&str; 3] = ["Staff", "Player", "Other"];

    async fn setup(dir: &Dir) -> (Connections, Store, [AccountId; 3]) {
        let mut slots = connections().await.unwrap();
        let ledger = dir.open_with(ledger::Options::default()).await;
        let (store, ids) = Store::with(&ledger, NAMES).await.unwrap();
        slots.hub.load(&ledger).await.unwrap();
        slots.hub.add_operator(ids[0]).unwrap();
        slots.ledger = ledger;
        (slots, store, ids)
    }
    fn login(slots: &mut Connections, id: AccountId, now: u64) -> Option<SecretValue> {
        slots.admit(Verified(id, "Player".into()), Default::default(), now)
    }
    fn ban(ms: Option<u64>) -> Ask {
        Ask::Sanction(BAN, "Player".into(), ms, "cheating".into())
    }
    impl Connections {
        /// Makes a change and waits until it is stored.
        async fn act(
            &mut self,
            store: &Store,
            account: AccountId,
            intent: Ask,
            now: u64,
        ) -> ComfortResult<()> {
            self.decide(store, account, intent, now).await?;
            self.save_records(true).await;
            Ok(())
        }
        /// Looks names up first, without a player in a world.
        async fn decide(
            &mut self,
            store: &Store,
            account: AccountId,
            intent: Ask,
            now: u64,
        ) -> ComfortResult<Reply> {
            let names = Names::default();
            let ask = intent.clone();
            let result = self.moderate(&names, account, intent, now).await;
            let Some(wanted) = names.missing() else {
                return result;
            };
            let names = Names::read(store, wanted).await.unwrap();
            self.moderate(&names, account, ask, now).await
        }
    }
    fn unban() -> Ask {
        Ask::Pardon(BAN, "Player".into(), "appeal accepted".into())
    }

    #[tokio::test]
    async fn a_ban_ends_sessions_and_refuses_logins_until_lifted() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, store, [staff, player, other]) = setup(&dir).await;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        // One session in a world, one ticket that was not used yet.
        let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend(login(&mut slots, player, 0).unwrap().expose_bytes());
        slots.event(state, 1, 0, &[], 0)?;
        slots.event(state, 3, 0, &wire, 0)?;
        assert_eq!(state.players.len(), 1);
        assert!(slots.act(&store, player, ban(None), 1).await.is_err());
        assert!(slots.act(&store, other, unban(), 1).await.is_err());
        slots.act(&store, staff, ban(None), 1).await?;
        // The very next packet is refused and the timer closes the connection.
        assert!(slots.event(state, 3, 0, &[4; 61], 1).is_err());
        assert_eq!(slots.gate.expire(state).len(), 1);
        assert!(state.players.is_empty());
        assert!(login(&mut slots, player, 2).is_none());
        assert!(login(&mut slots, other, 2).is_some());

        // A second ban does not hide behind the first one when both are lifted.
        slots.act(&store, staff, ban(Some(500)), 3).await?;
        slots.act(&store, staff, unban(), 4).await?;
        assert!(login(&mut slots, player, 5).is_some());
        assert!(slots.act(&store, staff, unban(), 6).await.is_err());
        Ok(())
    }

    /// Console lines and results waiting for a slot.
    fn heard(slots: &mut Connections, slot: usize) -> String {
        let mine = |(to, p): &(u64, Vec<u8>)| (to & 1 << slot != 0).then(|| p.clone());
        let bytes: Vec<u8> = slots.hub.queue.iter().filter_map(mine).flatten().collect();
        slots.hub.queue.retain(|(to, _)| to & 1 << slot == 0);
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[test]
    fn bundles_are_never_sent_in_short_frames() {
        let mut hub = Hub::new(Features::default()).unwrap();
        let line = logon::console("hello");
        let bundle = logon::ordered_packets(&[&line, &line]);
        assert!(bundle.len() < 512);
        hub.push(1, bundle.clone());
        assert!(hub.queue.is_empty(), "only for one client");
        hub.answer(3, bundle.into());
        hub.answer(3, line.clone().into());
        let mut frames = observers::Frames::default();
        hub.drain(&mut frames);
        assert_eq!(frames.count, 2);
        // The mark of a long frame, then a short one with its length.
        assert_eq!(frames.bytes[8..10], [0xff, 0xff]);
        let short = frames.bytes.len() - line.len() - 2;
        assert_eq!(
            frames.bytes[short..short + 2],
            (line.len() as u16).to_le_bytes()
        );
    }

    #[tokio::test]
    async fn answers_and_their_effects_wait_for_the_store() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, _, [owner, other, _]) = setup(&dir).await;
        slots.ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        (slots.writers[0], slots.writers[1]) = (Some(owner), Some(other));
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("MINE")?;
        let ledger = &slots.ledger;
        ledger.enter(state, &world, Some(owner)).await?;
        slots.directory.set_owner(&world, owner);
        let give = || Policy::Access(AccessChange::Transfer { to: other });
        let then = || Rights {
            world: world.clone(),
            listed: None,
            owner: Some(other),
            tell: Some((owner, "no longer yours".into())),
            answer: "all yours".into(),
        };
        // The first attempt is refused by the store, the second one is kept.
        for (kind, kept) in [(1, false), (0, true)] {
            slots.policy(other, owner, give(), then()).await?;
            // The right counts at once, but nobody has heard of it.
            slots.confirm_edits(state).await;
            assert!(slots.hub.queue.is_empty());
            assert_eq!(slots.directory.owner(&world), Some(owner));
            assert!(slots.policy(owner, owner, give(), then()).await.is_err());
            let ledger = &slots.ledger;
            ledger.fault(kind);
            ledger.work(0).await?;
            while !slots.unconfirmed.is_empty() {
                tokio::task::yield_now().await;
                slots.confirm_edits(state).await;
            }
            let (mine, theirs) = (heard(&mut slots, 0), heard(&mut slots, 1));
            assert_eq!(mine.contains("no longer yours"), kept);
            assert_eq!(theirs.contains("all yours"), kept);
            assert_eq!(theirs.contains("could not be saved"), !kept);
            let now = if kept { other } else { owner };
            assert_eq!(slots.directory.owner(&world), Some(now));
            let land = slots.ledger.land(&world).await.unwrap();
            assert_eq!(land.access.owner(), Some(now));
        }
        Ok(())
    }

    #[tokio::test]
    async fn answers_follow_the_account_and_come_once() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, _, [owner, other, _]) = setup(&dir).await;
        slots.ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        let store = Store(slots.ledger.records());
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("MINE")?;
        let ledger = &slots.ledger;
        ledger.enter(state, &world, Some(owner)).await?;
        let point = Checkpoint {
            world: world.clone(),
            x: 5,
            floor: 6,
        };
        // Leaves before it is stored, and somebody else gets the slot. Then the same
        // with a player who is back in another slot.
        for back in [false, true] {
            (slots.writers[0], slots.accounts[0]) = (Some(owner), Some(owner));
            let change = Policy::Access(AccessChange::SetPublic {
                level: if back { Access::Visit } else { Access::Build },
            });
            let then = Rights {
                world: world.clone(),
                listed: None,
                owner: None,
                tell: None,
                answer: "done with that".into(),
            };
            slots.policy(owner, owner, change, then).await?;
            slots.save_personal(&store, owner, personal::Personal::Point(point.clone()));
            slots.forget(state, 0);
            (slots.writers[0], slots.accounts[0]) = (Some(other), Some(other));
            if back {
                (slots.writers[2], slots.accounts[2]) = (Some(owner), Some(owner));
            }
            slots.ledger.work(0).await?;
            while !slots.unconfirmed.is_empty() {
                tokio::task::yield_now().await;
                slots.confirm_edits(state).await;
            }
            slots.confirm_personal(state, 0, true).await;
            slots.confirm_edits(state).await;
            slots.confirm_personal(state, 0, true).await;
            assert!(heard(&mut slots, 0).is_empty(), "for somebody else");
            let told = heard(&mut slots, 2);
            assert_eq!(told.matches("done with that").count(), usize::from(back));
            assert_eq!(told.matches("Checkpoint saved").count(), usize::from(back));
            assert_eq!(slots.points[2].is_some(), back);
            assert!(slots.points[0].is_none());
        }
        Ok(())
    }

    #[tokio::test]
    async fn waiting_for_a_new_world_is_bounded_and_ends_with_the_connection() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, _, [a, b, c]) = setup(&dir).await;
        slots.ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let id = WorldId::parse("NEW")?;
        let fault = |slots: &Connections, n| slots.ledger.fault(n);
        fault(&slots, 205);
        for (slot, who) in [(0, a), (0, a), (1, b), (2, c)] {
            let answer = slots
                .await_world(state, slot, id.clone(), Some(who), b"join")
                .await;
            assert!(answer.is_empty());
        }
        assert_eq!(slots.arrivals.len(), 3, "one for each connection");
        assert_eq!(
            slots.directory.owner(&id),
            Some(a),
            "reserved for the first"
        );
        // One leaves. Whoever gets the slot must not receive the map.
        slots.forget(state, 0);
        slots.arrivals_step(state).await;
        assert!(slots.next_arrival().await.is_none());
        fault(&slots, 0);
        let mut served = Vec::new();
        while served.len() < 2 {
            tokio::task::yield_now().await;
            slots.arrivals_step(state).await;
            served.extend(slots.next_arrival().await.map(|(slot, _)| slot));
        }
        assert_eq!(served, [1, 2]);
        assert!(slots.next_arrival().await.is_none() && slots.hub.queue.is_empty());

        // The store refuses. Everyone is told, and the name is free again.
        let id = WorldId::parse("BAD")?;
        fault(&slots, 201);
        slots
            .await_world(state, 1, id.clone(), Some(b), b"join")
            .await;
        while !slots.arrivals.is_empty() {
            tokio::task::yield_now().await;
            slots.arrivals_step(state).await;
        }
        assert!(heard(&mut slots, 1).contains("OnFailedToEnterWorld"));
        assert_eq!(slots.directory.owner(&id), None);
        Ok(())
    }

    #[tokio::test]
    async fn records_count_once_stored_and_unknown_results_are_looked_up() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, store, [staff, player, other]) = setup(&dir).await;
        let unreliable = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        // Names still come from this one, because only the records are to fail.
        let _names = std::mem::replace(&mut slots.ledger, unreliable);
        (slots.writers[0], slots.writers[1]) = (Some(staff), Some(player));
        let fault = |slots: &Connections, n| slots.ledger.fault(n);
        // Refused, and stored without an answer.
        for (kind, kept) in [(101, false), (112, true)] {
            fault(&slots, kind);
            slots.decide(&store, staff, ban(None), 1).await?;
            assert!(!slots.hub.banned(player, 2), "not stored yet");
            // Made on top of the ban, and shares its fate.
            let report = Ask::Report("Other".into(), "rude in chat".into());
            slots.decide(&store, player, report, 1).await?;
            slots.save_records(true).await;
            fault(&slots, 0);
            assert_eq!(slots.hub.banned(player, 2), kept);
            let (told, asked) = (heard(&mut slots, 0), heard(&mut slots, 1));
            assert_eq!(told.contains("is banned for good"), kept);
            assert_eq!(told.contains("could not be saved"), !kept);
            assert_eq!(asked.contains("was sent"), kept);
            let ledger = &slots.ledger;
            let stored = ledger.moderation().await?.0;
            assert_eq!(stored.active(player, BAN, 2).is_some(), kept);
        }
        // The store is gone, and what was known before still counts.
        fault(&slots, 103);
        slots.decide(&store, staff, unban(), 3).await?;
        slots.save_records(true).await;
        assert!(slots.hub.banned(player, 4));
        assert!(slots.decide(&store, staff, unban(), 5).await.is_err());
        // It comes back and is read again.
        fault(&slots, 0);
        tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
        slots.save_records(false).await;
        slots.save_records(true).await;
        slots.act(&store, staff, unban(), 6).await?;
        assert!(!slots.hub.banned(player, 7));
        assert!(!slots.hub.banned(other, 7));
        Ok(())
    }

    #[tokio::test]
    async fn old_records_are_deleted_from_the_store() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, store, [staff, player, _]) = setup(&dir).await;
        let report = Ask::Report("Staff".into(), "rude in chat".into());
        slots.act(&store, player, report, 1).await?;
        slots.act(&store, staff, Ask::CloseReport(1), 2).await?;
        slots.act(&store, staff, ban(Some(100)), 3).await?;
        slots.act(&store, staff, ban(None), 4).await?;
        let mut left = Vec::new();
        for now in [
            2 + KEEP_REPORTS_MS - 1,
            // Too soon after the last look.
            2 + KEEP_REPORTS_MS,
            2 + KEEP_REPORTS_MS + PURGE_EVERY_MS,
            103 + KEEP_SANCTIONS_MS,
        ] {
            slots.purge_step(now);
            slots.save_records(true).await;
            let ledger = &slots.ledger;
            let mut stored = ledger.moderation().await?.0;
            left.push(stored.purge(u64::MAX, 0, 0));
        }
        // Everything still stored that has ended. The lasting ban never counts.
        assert_eq!(left, [2, 2, 1, 0]);
        assert!(slots.hub.banned(player, u64::MAX));
        // Changes are still accepted after a purge.
        slots.act(&store, staff, unban(), 5).await?;
        Ok(())
    }

    #[tokio::test]
    async fn an_unused_ticket_of_a_banned_account_is_worthless() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, store, [staff, player, _]) = setup(&dir).await;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend(login(&mut slots, player, 0).unwrap().expose_bytes());
        slots.act(&store, staff, ban(Some(100)), 1).await?;
        slots.event(engine.state_mut(), 1, 0, &[], 0)?;
        assert!(slots.event(engine.state_mut(), 3, 0, &wire, 0).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_full_report_queue_refuses_a_player_and_chat_still_flows() -> Result<()> {
        let dir = Dir::new();
        let mut slots = connections().await?;
        let ledger = dir.open_with(ledger::Options::default()).await;
        let (store, [staff, player, other]) = Store::with(&ledger, NAMES).await?;
        // The `/report` command only exists when social features are on.
        slots.hub = Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.hub.add_operator(staff)?;
        slots.ledger = ledger;
        (slots.writers[0], slots.writers[1], slots.writers[2]) =
            (Some(staff), Some(player), Some(other));
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("MINE")?;
        slots.ledger.enter(state, &world, None).await?;
        let mut wires = Vec::new();
        for slot in 0..3 {
            let id = [staff, player, other][slot];
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(login(&mut slots, id, 0).unwrap().expose_bytes());
            wires.push(wire);
        }
        for (slot, wire) in wires.iter().enumerate() {
            slots.event(state, 1, slot, &[], 0)?;
            slots.event(state, 3, slot, wire, 0)?;
        }
        // Fill the queue to its bound directly: many accounts reported in.
        let mut next = slots.hub.moderation.newest().clone();
        let mut made = 0usize;
        let mut from = 10_000u64;
        while made < MAX_OPEN_REPORTS {
            let reporter = account(from);
            for _ in 0..3 {
                if made == MAX_OPEN_REPORTS {
                    break;
                }
                next.report(reporter, player, "rude in chat", 0).unwrap();
                made += 1;
            }
            from += 1;
        }
        slots.hub.moderation = records::Document::new(next, Version::NEW);
        // A real player types the command: refused, and nothing was added. The name in
        // the command is looked up first, so the question is answered before the reply.
        let reply = slots
            .typed(&store, state, 1, player, "/report Other rude in chat", 2)
            .await?;
        while !slots.questions.is_empty() {
            tokio::task::yield_now().await;
            slots.answer_questions(state).await;
        }
        let mut frames = observers::Frames::default();
        slots.hub.drain(&mut frames);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&reply),
            String::from_utf8_lossy(&frames.bytes)
        );
        assert!(
            text.contains("report queue is full"),
            "a full queue took a player's report: {text}"
        );
        // Ordinary chat is not behind that queue: it is still delivered.
        let chat = slots
            .typed(&store, state, 1, player, "/all still talking", 3)
            .await?;
        assert!(
            String::from_utf8_lossy(&chat).is_empty(),
            "chat answered with a refusal: {chat:?}"
        );
        let heard_chat = heard(&mut slots, 1);
        assert!(
            heard_chat.contains("still talking"),
            "chat was held up by the report queue: {heard_chat}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn bans_survive_restarts_and_end_on_time() -> Result<()> {
        let dir = Dir::new();
        let (mut slots, store, [staff, player, _]) = setup(&dir).await;
        slots.act(&store, staff, ban(Some(100)), 1).await?;
        drop(slots);
        let (mut slots, store, _) = setup(&dir).await;
        assert!(login(&mut slots, player, 100).is_none());
        assert!(login(&mut slots, player, 101).is_some());
        // Operators cannot ban each other or themselves.
        let own = Ask::Sanction(BAN, "Staff".into(), None, "cheating".into());
        assert!(slots.act(&store, staff, own, 102).await.is_err());
        Ok(())
    }
}
