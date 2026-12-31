//! Guild membership, rights, vault, and cycle contribution commands and dialogs (R07.01–R07.03).
//!
//! Membership, vault container IDs, and bounded vault audit logs are stored through
//! `Document<Groups>` beside the simulation, keyed by each guild's never-reused serial ID.
//! Vault item transfers and cycle contributions execute as single atomic ledger transactions
//! with idempotent keys; startup recovery reconciles any receipts committed right before a crash.
use super::cards::FIST;
use super::hub::{say, Ask, Reply};
use super::menus::{Place, Sheet, Step};
use super::questions::Names;
use super::records::Follow;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use crate::commands::{Argument, Command as Definition};
use crate::dialogs::{NoticeKind, Tone};
use crate::social::{Channel, Group, GroupKind, Groups, Rank, VaultEntry, MILESTONES};
use crate::text::escape_native;

/// How long a guild invitation stays valid (24 hours).
const INVITE_MS: u64 = 24 * 60 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Create(String),
    Invite(String, Option<u64>),
    Accept(String),
    Decline(String),
    Leave(Option<u64>),
    Kick(String, Option<u64>),
    Rank(String, Rank, Option<u64>),
    Transfer(String, Option<u64>),
    Chat(String),
    VaultPut(u32, u32, Option<u64>),
    VaultTake(u32, u32, Option<u64>),
    VaultPolicy(Rank, Option<u64>),
    Contribute(u32, u32, Option<u64>),
}

type Definitions = Definition<Vec<Ask>>;

fn sub(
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
            Ok(crate::text::RichText::default())
        })
}

fn parse_serial_tag(raw: &str) -> Option<u64> {
    raw.strip_prefix('@').unwrap_or(raw).parse::<u64>().ok()
}

fn opt_serial(call: &crate::commands::Call) -> ComfortResult<Option<u64>> {
    let Some(raw) = call.try_text("guild") else {
        return Ok(None);
    };
    parse_serial_tag(raw)
        .map(Some)
        .ok_or_else(|| ComfortError::validation("invalid guild reference"))
}

/// Parses `<item (one or more words)> <count 1..200> [@<guild_serial>]` from the right so
/// displayed multi-word item names such as `cave background` work naturally.
fn parse_item_spec(spec: &str) -> ComfortResult<(u32, u32, Option<u64>)> {
    let mut tokens: Vec<&str> = spec.split_whitespace().collect();
    let expected = if tokens.last().is_some_and(|t| t.starts_with('@')) {
        let tag = tokens.pop().expect("checked");
        Some(
            tag.strip_prefix('@')
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or_else(|| ComfortError::validation("invalid guild reference"))?,
        )
    } else {
        None
    };
    let count_str = tokens
        .pop()
        .ok_or_else(|| ComfortError::validation("expected an item and a count from 1 to 200"))?;
    let count = count_str
        .parse::<u32>()
        .ok()
        .filter(|c| (1..=200).contains(c))
        .ok_or_else(|| ComfortError::validation("count: expected a number from 1 to 200"))?;
    if tokens.is_empty() {
        return Err(ComfortError::validation(
            "expected an item name or ID before the count",
        ));
    }
    let item_text = tokens.join(" ");
    let raw = blocks::named(&item_text).ok_or_else(|| {
        ComfortError::not_found("no such item. Write its number, or its name like cave background")
    })?;
    Ok((raw, count, expected))
}

fn check_guild(actual_serial: u64, expected: Option<u64>) -> ComfortResult<()> {
    if let Some(want) = expected {
        if actual_serial != want {
            return Err(ComfortError::conflict("you are no longer in that guild"));
        }
    }
    Ok(())
}

pub(super) fn commands() -> Definitions {
    let player = || Argument::word("player");
    let guild_id = || Argument::word("guild");
    let opt_gid = || Argument::word("guild").optional();
    let roles = ["member", "officer"];
    let policy_roles = ["member", "officer", "leader"];
    let vault = vec![
        sub("view", "View the guild vault", [], |_| {
            Ok(Ask::Show(Place::GuildVault(0)))
        }),
        sub(
            "put",
            "Deposit items into the guild vault",
            [Argument::text("item and count")],
            |c| {
                let (raw, count, expected) = parse_item_spec(c.text("item and count")?)?;
                Ok(Ask::Guild(Act::VaultPut(raw, count, expected)))
            },
        ),
        sub(
            "take",
            "Withdraw items from the guild vault",
            [Argument::text("item and count")],
            |c| {
                let (raw, count, expected) = parse_item_spec(c.text("item and count")?)?;
                Ok(Ask::Guild(Act::VaultTake(raw, count, expected)))
            },
        ),
        sub(
            "policy",
            "Set minimum rank required to withdraw from the vault",
            [Argument::one_of("rank", &policy_roles), opt_gid()],
            |c| {
                let rank = match c.text("rank")? {
                    "member" => Rank::Member,
                    "leader" => Rank::Leader,
                    _ => Rank::Officer,
                };
                Ok(Ask::Guild(Act::VaultPolicy(rank, opt_serial(c)?)))
            },
        ),
        sub("log", "View recent vault receipts", [], |_| {
            Ok(Ask::Show(Place::GuildVaultLog(0)))
        }),
    ]
    .into_iter()
    .fold(
        Definition::new("vault", "Guild vault storage and permissions"),
        Definition::subcommand,
    );
    let parts = vec![
        sub("info", "Your guild or open invitations", [], |_| {
            Ok(Ask::Show(Place::Guild))
        }),
        sub("list", "All guilds on this server", [], |_| {
            Ok(Ask::Show(Place::Guilds(0)))
        }),
        sub("invites", "Your open guild invitations", [], |_| {
            Ok(Ask::Show(Place::GuildInvites(0)))
        }),
        sub("members", "Members of your guild", [], |_| {
            Ok(Ask::Show(Place::GuildMembers(0)))
        }),
        sub(
            "create",
            "Start a new guild",
            [Argument::text("name")],
            |c| Ok(Ask::Guild(Act::Create(c.text("name")?.into()))),
        ),
        sub(
            "invite",
            "Invite a player to your guild",
            [player(), opt_gid()],
            |c| {
                Ok(Ask::Guild(Act::Invite(
                    c.text("player")?.into(),
                    opt_serial(c)?,
                )))
            },
        ),
        sub("accept", "Accept a guild invitation", [guild_id()], |c| {
            Ok(Ask::Guild(Act::Accept(c.text("guild")?.into())))
        }),
        sub("decline", "Decline a guild invitation", [guild_id()], |c| {
            Ok(Ask::Guild(Act::Decline(c.text("guild")?.into())))
        }),
        sub(
            "kick",
            "Remove a lower-ranked member",
            [player(), opt_gid()],
            |c| {
                Ok(Ask::Guild(Act::Kick(
                    c.text("player")?.into(),
                    opt_serial(c)?,
                )))
            },
        ),
        sub(
            "rank",
            "Set a member's rank",
            [player(), Argument::one_of("rank", &roles), opt_gid()],
            |c| {
                let rank = match c.text("rank")? {
                    "officer" => Rank::Officer,
                    _ => Rank::Member,
                };
                Ok(Ask::Guild(Act::Rank(
                    c.text("player")?.into(),
                    rank,
                    opt_serial(c)?,
                )))
            },
        ),
        sub(
            "transfer",
            "Hand leadership to another member",
            [player(), opt_gid()],
            |c| {
                Ok(Ask::Guild(Act::Transfer(
                    c.text("player")?.into(),
                    opt_serial(c)?,
                )))
            },
        ),
        sub("leave", "Leave your guild", [opt_gid()], |c| {
            Ok(Ask::Guild(Act::Leave(opt_serial(c)?)))
        }),
        sub(
            "chat",
            "Speak to your guild",
            [Argument::text("text")],
            |c| Ok(Ask::Guild(Act::Chat(c.text("text")?.into()))),
        ),
        sub(
            "contributions",
            "Guild cycle contributions and milestones",
            [],
            |_| Ok(Ask::Show(Place::GuildContributions(0))),
        )
        .alias("progress"),
        sub(
            "contribute",
            "Contribute items toward your guild's cycle score",
            [Argument::text("item and count")],
            |c| {
                let (raw, count, expected) = parse_item_spec(c.text("item and count")?)?;
                Ok(Ask::Guild(Act::Contribute(raw, count, expected)))
            },
        ),
        vault,
    ];
    parts.into_iter().fold(
        Definition::new("guild", "Guilds and membership"),
        Definition::subcommand,
    )
}

fn sorted_members(g: &Group) -> Vec<(AccountId, Rank)> {
    let mut list: Vec<_> = g.members().iter().map(|(id, r)| (*id, *r)).collect();
    list.sort_by_key(|(id, rank)| (std::cmp::Reverse(*rank), *id));
    list
}

fn resolve_guild_id(groups: &Groups, raw: &str) -> ComfortResult<DefId> {
    if let Ok(id) = DefId::parse(raw) {
        if groups.get(&id).is_ok() {
            return Ok(id);
        }
    }
    if let Ok(slug) = Groups::slug_for(raw) {
        if groups.get(&slug).is_ok() {
            return Ok(slug);
        }
    }
    Err(ComfortError::not_found("no guild with that id"))
}

fn item_label(raw: u32) -> String {
    blocks::name(raw)
        .map(std::borrow::Cow::into_owned)
        .unwrap_or_else(|| format!("item {raw}"))
}

impl Connections {
    pub(super) async fn act_on_guild(
        &mut self,
        names: &Names,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        act: Act,
        now: u64,
    ) -> ComfortResult<Reply> {
        if let Act::Chat(text) = act {
            if self
                .hub
                .groups
                .newest()
                .of(account, GroupKind::Guild)
                .is_none()
            {
                return Err(ComfortError::forbidden("you are not in a guild"));
            }
            let channel = Channel::Group(GroupKind::Guild);
            return self.speak(state, slot, account, (&channel, false), &text, now);
        }

        if let Act::VaultPut(raw, count, expected) | Act::VaultTake(raw, count, expected) = act {
            let deposit = matches!(act, Act::VaultPut(..));
            if self.deal_of(account).is_some() {
                return Err(ComfortError::conflict("Finish your trade first."));
            }
            let (serial, existing) = {
                let groups = self.hub.groups.newest();
                let (_, g) = groups
                    .of(account, GroupKind::Guild)
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(g.serial(), expected)?;
                if deposit {
                    g.can_deposit(account)?;
                } else {
                    g.can_withdraw(account)?;
                }
                (g.serial(), g.vault())
            };
            self.hub.vault_seq = self.hub.vault_seq.wrapping_add(1);
            let dir = if deposit { "put" } else { "take" };
            let key = format!(
                "gvault:{}:{}:{}:{}:{}",
                serial,
                account.get(),
                dir,
                now,
                self.hub.vault_seq
            );
            let moved = if deposit {
                self.ledger
                    .vault_deposit_later(account, serial, existing, (raw, count), &key)
                    .await?
            } else {
                self.ledger
                    .vault_withdraw_later(account, serial, existing, (raw, count), &key)
                    .await?
            };
            self.sync(state, account).await?;
            self.unconfirmed.push(Unconfirmed {
                ticket: moved.ticket,
                account,
                change: Change::GuildVault(Box::new(moved)),
            });
            return say("");
        }

        if let Act::Contribute(raw, count, expected) = act {
            if self.deal_of(account).is_some() {
                return Err(ComfortError::conflict("Finish your trade first."));
            }
            let (serial, gid, cycle) = {
                let groups = self.hub.groups.newest();
                let league = self.hub.league.newest();
                let (serial, gid, _) = league.can_contribute(groups, account)?;
                check_guild(serial, expected)?;
                (serial, gid, league.cycle)
            };
            self.hub.contrib_seq = self.hub.contrib_seq.wrapping_add(1);
            let key = format!(
                "gcontrib:{}:{}:{}:{}:{}",
                cycle,
                serial,
                account.get(),
                now,
                self.hub.contrib_seq
            );
            let contributed = self
                .ledger
                .contribute_later(account, serial, &gid, cycle, (raw, count), &key)
                .await?;
            self.sync(state, account).await?;
            self.unconfirmed.push(Unconfirmed {
                ticket: contributed.ticket,
                account,
                change: Change::GuildContribution(Box::new(contributed)),
            });
            return say("");
        }

        let mut next = self.hub.groups.newest().clone();
        let relations = self.hub.relations.newest();
        let mut notice = None;
        let mut notices = Vec::new();
        let me = self.name_of(slot);

        let reply = match act {
            Act::Chat(_) | Act::VaultPut(..) | Act::VaultTake(..) | Act::Contribute(..) => {
                unreachable!()
            }
            Act::VaultPolicy(min_rank, expected) => {
                let (gid, gname, serial) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone(), g.serial()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                next.set_vault_policy(&gid, account, min_rank)?;
                format!(
                    "Vault withdrawals in {} now require {} or higher.",
                    escape_native(&gname),
                    min_rank.name()
                )
            }
            Act::Create(name) => {
                let name = name.trim();
                let id = Groups::slug_for(name)?;
                next.create(id.clone(), GroupKind::Guild, name, account)?;
                format!(
                    "Guild {} ({id}) created. You are the leader.",
                    escape_native(name)
                )
            }
            Act::Invite(target_name, expected) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname, serial) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone(), g.serial()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                next.invite_at(&gid, account, target, now, now.saturating_add(INVITE_MS))?;
                if !relations.ignores(target, account) {
                    notice = Some((
                        target,
                        format!(
                            "{me} invited you to guild {}. Type /guild accept {gid}.",
                            escape_native(&gname)
                        ),
                    ));
                }
                format!("Invited {shown} to {}.", escape_native(&gname))
            }
            Act::Accept(raw) => {
                let gid = resolve_guild_id(&next, &raw)?;
                let g = next.get(&gid)?;
                if g.kind != GroupKind::Guild {
                    return Err(ComfortError::not_found("no guild with that id"));
                }
                let gname = g.name.clone();
                let existing: Vec<AccountId> = g.members().keys().copied().collect();
                next.accept(&gid, account, now)?;
                let text = format!("{me} joined {}.", escape_native(&gname));
                for member in existing {
                    if member != account && !relations.ignores(member, account) {
                        notices.push((member, text.clone()));
                    }
                }
                format!("You joined {}.", escape_native(&gname))
            }
            Act::Decline(raw) => {
                let gid = resolve_guild_id(&next, &raw)?;
                let g = next.get(&gid)?;
                if g.kind != GroupKind::Guild {
                    return Err(ComfortError::not_found("no guild with that id"));
                }
                let gname = g.name.clone();
                next.decline(&gid, account)?;
                format!("Declined invitation to {}.", escape_native(&gname))
            }
            Act::Kick(target_name, expected) => {
                let (target, shown) = names.account(&target_name)?;
                if target == account {
                    return Err(ComfortError::validation(
                        "use /guild leave to leave your guild",
                    ));
                }
                let (gid, gname, serial) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone(), g.serial()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                next.remove(&gid, account, target)?;
                notice = Some((
                    target,
                    format!("You were removed from {}.", escape_native(&gname)),
                ));
                if let Ok(remaining) = next.get(&gid) {
                    let text = format!("{shown} was removed from {}.", escape_native(&gname));
                    for &member in remaining.members().keys() {
                        if member != account && !relations.ignores(member, account) {
                            notices.push((member, text.clone()));
                        }
                    }
                }
                format!("Removed {shown} from {}.", escape_native(&gname))
            }
            Act::Rank(target_name, rank, expected) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname, serial) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone(), g.serial()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                next.set_rank(&gid, account, target, rank)?;
                notice = Some((
                    target,
                    format!(
                        "Your rank in {} is now {}.",
                        escape_native(&gname),
                        rank.name()
                    ),
                ));
                if let Ok(g) = next.get(&gid) {
                    let text = format!(
                        "{shown} is now {} in {}.",
                        rank.name(),
                        escape_native(&gname)
                    );
                    for &member in g.members().keys() {
                        if member != account
                            && member != target
                            && !relations.ignores(member, account)
                        {
                            notices.push((member, text.clone()));
                        }
                    }
                }
                format!(
                    "{shown} is now {} in {}.",
                    rank.name(),
                    escape_native(&gname)
                )
            }
            Act::Transfer(target_name, expected) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname, serial) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone(), g.serial()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                next.set_rank(&gid, account, target, Rank::Leader)?;
                notice = Some((
                    target,
                    format!("You are now the leader of {}.", escape_native(&gname)),
                ));
                if let Ok(g) = next.get(&gid) {
                    let text = format!("{shown} is now the leader of {}.", escape_native(&gname));
                    for &member in g.members().keys() {
                        if member != account
                            && member != target
                            && !relations.ignores(member, account)
                        {
                            notices.push((member, text.clone()));
                        }
                    }
                }
                format!(
                    "{shown} is now the leader of {}. You are now officer.",
                    escape_native(&gname)
                )
            }
            Act::Leave(expected) => {
                let (gid, gname, serial, was_leader, lone, vault_id) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| {
                        (
                            id.clone(),
                            g.name.clone(),
                            g.serial(),
                            g.rank_of(account) == Some(Rank::Leader),
                            g.members().len() == 1,
                            g.vault(),
                        )
                    })
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                check_guild(serial, expected)?;
                if lone
                    && !self
                        .ledger
                        .vault_contents_of(serial, vault_id)
                        .await
                        .is_empty()
                {
                    return Err(ComfortError::conflict(
                        "empty the guild vault before dissolving the guild",
                    ));
                }
                next.remove(&gid, account, account)?;
                match next.get(&gid).ok() {
                    Some(remaining) => {
                        let heir = was_leader.then(|| remaining.leader()).flatten();
                        let left_text = format!("{me} left {}.", escape_native(&gname));
                        for &member in remaining.members().keys() {
                            if Some(member) == heir {
                                notices.push((
                                    member,
                                    format!(
                                        "{me} left {}. You are now the leader.",
                                        escape_native(&gname)
                                    ),
                                ));
                            } else if !relations.ignores(member, account) {
                                notices.push((member, left_text.clone()));
                            }
                        }
                        format!("You left {}.", escape_native(&gname))
                    }
                    None => format!(
                        "You left {}. The guild was dissolved.",
                        escape_native(&gname)
                    ),
                }
            }
        };

        let then = Follow {
            account: Some(account),
            answer: reply,
            notice,
            notices,
            now,
            ..Follow::default()
        };
        if next == *self.hub.groups.newest() && self.hub.groups.idle() {
            self.follow(then, true);
        } else {
            self.hub.groups.change(next, then)?;
        }
        say("")
    }

    /// Persists a confirmed vault move's container ID and receipt entry into
    /// `Document<Groups>` and notifies the acting player.
    pub(super) fn finish_guild_vault(&mut self, moved: super::ledger::vault::VaultMove) {
        let mut next = self.hub.groups.newest().clone();
        let entry = VaultEntry {
            receipt: moved.receipt,
            actor: moved.account,
            deposit: moved.deposit,
            item: moved.item,
            count: moved.count,
            at: moved.at,
        };
        next.record_vault_by_serial(moved.guild_serial, moved.container, entry);
        let what = item_label(moved.item);
        let verb = if moved.deposit {
            "Deposited"
        } else {
            "Withdrew"
        };
        let answer = format!(
            "{verb} {} {what} {} the guild vault (receipt #{}).",
            moved.count,
            if moved.deposit { "into" } else { "from" },
            moved.receipt
        );
        let then = Follow {
            account: Some(moved.account),
            answer,
            now: moved.at,
            ..Follow::default()
        };
        if next == *self.hub.groups.newest() && self.hub.groups.idle() {
            self.follow(then, true);
        } else {
            let _ = self.hub.groups.change(next, then);
        }
    }

    pub(super) async fn guild_page(
        &self,
        names: &Names,
        bag: Vec<(u32, u32)>,
        account: AccountId,
        place: &Place,
        now: u64,
    ) -> Option<ComfortResult<Sheet>> {
        if !matches!(
            place,
            Place::Guild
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
        ) {
            return None;
        }
        if !self.hub.features.social {
            return Some(Err(ComfortError::not_found("this is switched off")));
        }
        let groups = self.hub.groups.newest();
        Some(match place {
            Place::Guild => self.guild_overview(groups, account, now),
            Place::Guilds(page) => self.guild_directory(groups, names, account, *page),
            Place::GuildCreate => guild_create(),
            Place::GuildInvites(page) => guild_invites(groups, account, *page, now),
            Place::GuildMembers(page) => guild_members(groups, names, account, *page),
            Place::GuildMember(id) => guild_member(groups, names, account, *id),
            Place::GuildTransfer => guild_transfer(groups, account),
            Place::GuildLeave => guild_leave(groups, account),
            Place::GuildVault(page) => self.guild_vault(groups, account, *page).await,
            Place::GuildVaultPick(page) => guild_vault_pick(groups, &bag, account, *page),
            Place::GuildVaultPut(raw) => guild_vault_put(groups, &bag, account, *raw),
            Place::GuildVaultTake(raw) => self.guild_vault_take(groups, account, *raw).await,
            Place::GuildVaultLog(page) => guild_vault_log(groups, names, account, *page),
            Place::GuildContributions(page) => {
                self.guild_contributions(groups, names, account, *page)
            }
            Place::GuildContribPick(page) => guild_contrib_pick(groups, &bag, account, *page),
            Place::GuildContribPut(raw) => guild_contrib_put(groups, &bag, account, *raw),
            _ => unreachable!(),
        })
    }

    fn guild_overview(
        &self,
        groups: &Groups,
        account: AccountId,
        now: u64,
    ) -> ComfortResult<Sheet> {
        if let Some((gid, g)) = groups.of(account, GroupKind::Guild) {
            let rank = g.rank_of(account).unwrap_or(Rank::Member);
            let count = g.members().len();
            let cap = GroupKind::Guild.capacity();
            let serial = g.serial();
            let s = Sheet::new("guild", &escape_native(&g.name), FIST)?
                .text(format!("ID: {gid}"))
                .text(format!("Your rank: {}", rank.name()))
                .text(format!("Members: {count} / {cap}"))
                .space()
                .go("members", "Members", Place::GuildMembers(0))
                .go("vault", "Guild vault", Place::GuildVault(0))
                .go(
                    "contributions",
                    "Contributions",
                    Place::GuildContributions(0),
                )
                .go("directory", "All guilds", Place::Guilds(0))
                .when(rank >= Rank::Officer, |s| {
                    s.space().write("player", "Invite a player", 3, 20).submit(
                        "invite",
                        "Send invite",
                        Tone::Primary,
                        format!("/guild invite {{player}} @{serial}"),
                    )
                })
                .when(rank == Rank::Leader && count > 1, |s| {
                    s.go("transfer", "Transfer leadership", Place::GuildTransfer)
                })
                .space()
                .go("leave", "Leave guild", Place::GuildLeave);
            Ok(s.back(Place::Home))
        } else {
            let invites = groups.invites_for(account, GroupKind::Guild, now);
            let s = Sheet::new("guild", "Guild", FIST)?
                .text("You are not in a guild.")
                .when(!invites.is_empty(), |s| {
                    s.text(format!("Open invitations: {}", invites.len())).go(
                        "invites",
                        "View invitations",
                        Place::GuildInvites(0),
                    )
                })
                .space()
                .go("create", "Create a guild", Place::GuildCreate)
                .go("directory", "Browse guilds", Place::Guilds(0));
            Ok(s.back(Place::Home))
        }
    }

    async fn guild_vault(
        &self,
        groups: &Groups,
        account: AccountId,
        page: usize,
    ) -> ComfortResult<Sheet> {
        let (_, g) = groups
            .of(account, GroupKind::Guild)
            .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
        let rank = g.rank_of(account).unwrap_or(Rank::Member);
        let serial = g.serial();
        let may_take = g.can_withdraw(account).is_ok();
        let items = self.ledger.vault_contents_of(serial, g.vault()).await;
        let mut s = Sheet::new("guildvault", "Guild vault", FIST)?
            .text(format!(
                "Guild: {} | Withdraw rank: {}",
                escape_native(&g.name),
                g.vault_withdraw_rank().name()
            ))
            .when(items.is_empty(), |s| s.text("The guild vault is empty."))
            .rows(&items, page, Place::GuildVault, |(raw, count)| {
                let label = format!("{} (id {}): {}", item_label(*raw), raw, count);
                let step = may_take.then_some(Step::Go(Place::GuildVaultTake(*raw)));
                (label, step)
            })
            .space()
            .go("pick", "Deposit from backpack", Place::GuildVaultPick(0))
            .space()
            .write("item", "Item name or ID", 1, 32)
            .with(|d| d.number("count", "Count", 1, 1, 200))
            .submit(
                "deposit",
                "Deposit",
                Tone::Primary,
                format!("/guild vault put {{item}} {{count}} @{serial}"),
            )
            .when(may_take, |s| {
                s.submit(
                    "withdraw",
                    "Withdraw",
                    Tone::Plain,
                    format!("/guild vault take {{item}} {{count}} @{serial}"),
                )
            });
        if rank == Rank::Leader {
            s = s
                .space()
                .text("Set minimum withdraw rank:")
                .types(
                    "policy.member",
                    "Allow members",
                    Tone::Plain,
                    format!("/guild vault policy member @{serial}"),
                )
                .types(
                    "policy.officer",
                    "Officers only",
                    Tone::Plain,
                    format!("/guild vault policy officer @{serial}"),
                )
                .types(
                    "policy.leader",
                    "Leader only",
                    Tone::Plain,
                    format!("/guild vault policy leader @{serial}"),
                );
        }
        Ok(s.space()
            .go("log", "Vault receipts", Place::GuildVaultLog(0))
            .back(Place::Guild))
    }

    async fn guild_vault_take(
        &self,
        groups: &Groups,
        account: AccountId,
        raw: u32,
    ) -> ComfortResult<Sheet> {
        let (_, g) = groups
            .of(account, GroupKind::Guild)
            .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
        g.can_withdraw(account)?;
        let serial = g.serial();
        let items = self.ledger.vault_contents_of(serial, g.vault()).await;
        let held = items
            .iter()
            .find(|(id, _)| *id == raw)
            .map_or(0, |(_, n)| *n);
        let name = item_label(raw);
        let s = Sheet::new("guildvaulttake", &format!("Withdraw {name}"), raw)?
            .text(format!("In guild vault: {held} {name}."))
            .when(held == 0, |s| s.text("None left in the vault."))
            .when(held > 0, |s| {
                let most = i64::from(held.min(200));
                s.with(|d| d.number("count", "Count", 1, 1, most)).submit(
                    "withdraw",
                    "Withdraw",
                    Tone::Primary,
                    format!("/guild vault take {raw} {{count}} @{serial}"),
                )
            });
        Ok(s.back(Place::GuildVault(0)))
    }

    /// Credits a confirmed item contribution into `Document<GuildLeague>` and broadcasts
    /// any newly reached milestones to guild members.
    pub(super) fn finish_guild_contribution(
        &mut self,
        contrib: super::ledger::league::Contributed,
        now: u64,
    ) {
        let mut next = self.hub.league.newest().clone();
        let groups = self.hub.groups.newest();
        let relations = self.hub.relations.newest();
        let gname = groups
            .find_by_serial(contrib.guild_serial)
            .map(|(_, g)| g.name.clone())
            .unwrap_or_else(|| contrib.guild.as_str().to_owned());
        let outcome = match next.record_contribution(
            groups,
            contrib.account,
            contrib.points,
            now,
            Some(contrib.receipt),
        ) {
            Ok(outcome) => outcome,
            Err(_) => {
                // The items were already charged in the ledger; reconcile against the
                // original guild serial so burned items are not lost if membership changed mid-commit.
                next.reconcile_receipt(
                    contrib.cycle,
                    contrib.guild_serial,
                    Some(contrib.guild.clone()),
                    gname.clone(),
                    contrib.account,
                    contrib.points,
                    now,
                    contrib.receipt,
                );
                let total = next.standing(contrib.guild_serial).map_or(0, |s| s.total);
                let member_total = next
                    .standing(contrib.guild_serial)
                    .and_then(|s| s.members.get(&contrib.account).copied())
                    .unwrap_or(0);
                crate::social::ContributionOutcome {
                    cycle: contrib.cycle,
                    guild_serial: contrib.guild_serial,
                    guild: contrib.guild.clone(),
                    guild_name: gname,
                    total,
                    member_total,
                    new_milestones: Vec::new(),
                }
            }
        };
        let mut notices = Vec::new();
        if let Some((_, g)) = groups.find_by_serial(outcome.guild_serial) {
            for &m in &outcome.new_milestones {
                let text = format!(
                    "{} reached the {} contribution milestone! (Total: {} pts)",
                    escape_native(&outcome.guild_name),
                    m,
                    outcome.total
                );
                for &member in g.members().keys() {
                    if member != contrib.account && !relations.ignores(member, contrib.account) {
                        notices.push((member, text.clone()));
                    }
                }
            }
        }
        let what = item_label(contrib.item);
        let mut answer = format!(
            "Contributed {} {} (+{} pts, receipt #{}). Guild total: {} pts.",
            contrib.count, what, contrib.points, contrib.receipt, outcome.total
        );
        if !outcome.new_milestones.is_empty() {
            let hit: Vec<String> = outcome
                .new_milestones
                .iter()
                .map(|m| m.to_string())
                .collect();
            answer.push_str(&format!(" Milestone reached: {}!", hit.join(", ")));
        }
        let then = Follow {
            account: Some(contrib.account),
            answer,
            notices,
            now,
            ..Follow::default()
        };
        if next == *self.hub.league.newest() && self.hub.league.idle() {
            self.follow(then, true);
        } else {
            let _ = self.hub.league.change(next, then);
        }
    }

    /// Credits gameplay deeds (breaking, planting, harvesting, trading) toward the
    /// player's active guild cycle when social features are enabled and membership is
    /// not frozen to another guild.
    pub(super) fn record_guild_deed(
        &mut self,
        account: AccountId,
        deed: super::missions::Deed,
        now: u64,
    ) {
        if !self.hub.features.social {
            return;
        }
        let points = match deed {
            super::missions::Deed::Broke(_) => 1,
            super::missions::Deed::Planted(_) => 2,
            super::missions::Deed::Harvested(_) => 5,
            super::missions::Deed::Bought(_, n) | super::missions::Deed::Sold(_, n) => {
                u64::from(n.min(20))
            }
        };
        let mut next = self.hub.league.newest().clone();
        let groups = self.hub.groups.newest();
        let Ok(outcome) = next.record_contribution(groups, account, points, now, None) else {
            return;
        };
        let mut notices = Vec::new();
        if !outcome.new_milestones.is_empty() {
            let relations = self.hub.relations.newest();
            if let Some((_, g)) = groups.find_by_serial(outcome.guild_serial) {
                for &m in &outcome.new_milestones {
                    let text = format!(
                        "{} reached the {} contribution milestone! (Total: {} pts)",
                        escape_native(&outcome.guild_name),
                        m,
                        outcome.total
                    );
                    for &member in g.members().keys() {
                        if member == account || !relations.ignores(member, account) {
                            notices.push((member, text.clone()));
                        }
                    }
                }
            }
        }
        let then = if notices.is_empty() {
            Follow::default()
        } else {
            Follow {
                account: Some(account),
                notices,
                now,
                ..Follow::default()
            }
        };
        let _ = self.hub.league.change(next, then);
    }

    fn guild_contributions(
        &self,
        groups: &Groups,
        names: &Names,
        account: AccountId,
        page: usize,
    ) -> ComfortResult<Sheet> {
        let (_, g) = groups
            .of(account, GroupKind::Guild)
            .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
        let serial = g.serial();
        let league = self.hub.league.newest();
        let standing = league.standing(serial);
        let total = standing.map_or(0, |s| s.total);
        let mine = standing
            .and_then(|s| s.members.get(&account).copied())
            .unwrap_or(0);
        let reached = standing.map_or(0, |s| usize::from(s.milestones));
        let next_milestone = MILESTONES.get(reached).copied();
        let frozen_elsewhere = league
            .frozen_guild(account)
            .filter(|locked| *locked != serial);
        let contributors = standing
            .map(|s| s.top_contributors(GroupKind::Guild.capacity()))
            .unwrap_or_default();

        let milestone_line = match next_milestone {
            Some(target) => format!(
                "Milestones: {reached} / {} (next at {target} pts)",
                MILESTONES.len()
            ),
            None => format!(
                "Milestones: {} / {} (all reached)",
                MILESTONES.len(),
                MILESTONES.len()
            ),
        };

        let mut s = Sheet::new("guildcontrib", "Guild contributions", FIST)?
            .text(format!(
                "Cycle #{} - {} | Total: {} pts",
                league.cycle,
                escape_native(&g.name),
                total
            ))
            .text(format!("Your contribution: {mine} pts"))
            .text(milestone_line);

        if let Some(other_serial) = frozen_elsewhere {
            let other_label = league
                .standing(other_serial)
                .map(|st| st.name.clone())
                .or_else(|| {
                    groups
                        .find_by_serial(other_serial)
                        .map(|(_, og)| og.name.clone())
                })
                .unwrap_or_else(|| format!("#{other_serial}"));
            let note = format!(
                "Your contribution membership is frozen to guild {} for Cycle #{}.",
                escape_native(&other_label),
                league.cycle
            );
            s = s.with(|d| d.notice(NoticeKind::Warning, note.as_str()));
        }

        s = s
            .space()
            .when(contributors.is_empty(), |s| {
                s.text("No contributions recorded in this cycle yet.")
            })
            .rows(
                &contributors,
                page,
                Place::GuildContributions,
                |(id, pts)| {
                    let own = if *id == account { " (you)" } else { "" };
                    (format!("{}{own}: {pts} pts", names.show(*id)), None)
                },
            );

        if frozen_elsewhere.is_none() {
            s = s
                .space()
                .go(
                    "pick",
                    "Contribute from backpack",
                    Place::GuildContribPick(0),
                )
                .space()
                .text(format!(
                    "Contribute items ({} pts each):",
                    super::ledger::league::POINTS_PER_ITEM
                ))
                .write("item", "Item name or ID", 1, 32)
                .with(|d| d.number("count", "Count", 1, 1, 200))
                .submit(
                    "contribute",
                    "Contribute",
                    Tone::Primary,
                    format!("/guild contribute {{item}} {{count}} @{serial}"),
                );
        }

        Ok(s.back(Place::Guild))
    }

    fn guild_directory(
        &self,
        groups: &Groups,
        names: &Names,
        account: AccountId,
        page: usize,
    ) -> ComfortResult<Sheet> {
        let mut all = groups.list(GroupKind::Guild);
        all.sort_by(|(a_id, a), (b_id, b)| {
            b.members()
                .len()
                .cmp(&a.members().len())
                .then_with(|| a_id.cmp(b_id))
        });
        let mine = groups
            .of(account, GroupKind::Guild)
            .map(|(id, _)| id.clone());
        let s = Sheet::new("guilds", "Guild directory", FIST)?
            .when(all.is_empty(), |s| s.text("No guilds exist yet."))
            .rows(&all, page, Place::Guilds, |(id, g)| {
                let leader = g
                    .leader()
                    .map(|l| names.show(l))
                    .unwrap_or_else(|| "unknown".into());
                let own = if mine.as_ref() == Some(*id) {
                    " (yours)"
                } else {
                    ""
                };
                let label = format!(
                    "{} ({}) - {} members, leader {}{own}",
                    escape_native(&g.name),
                    id,
                    g.members().len(),
                    leader
                );
                (label, None)
            })
            .space()
            .when(mine.is_none(), |s| {
                s.go("create", "Create a guild", Place::GuildCreate).go(
                    "invites",
                    "Invitations",
                    Place::GuildInvites(0),
                )
            });
        Ok(s.back(Place::Guild))
    }
}

fn guild_vault_log(
    groups: &Groups,
    names: &Names,
    account: AccountId,
    page: usize,
) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let rev: Vec<_> = g.vault_log().iter().rev().collect();
    let s = Sheet::new("guildvaultlog", "Guild vault receipts", FIST)?
        .when(rev.is_empty(), |s| s.text("No vault transactions yet."))
        .rows(&rev, page, Place::GuildVaultLog, |e| {
            let verb = if e.deposit { "deposited" } else { "withdrew" };
            let line = format!(
                "#{}: {} {verb} {} {}",
                e.receipt,
                names.show(e.actor),
                e.count,
                item_label(e.item)
            );
            (line, None)
        });
    Ok(s.back(Place::GuildVault(0)))
}

fn guild_vault_pick(
    groups: &Groups,
    bag: &[(u32, u32)],
    account: AccountId,
    page: usize,
) -> ComfortResult<Sheet> {
    groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    Ok(Sheet::new("guildvaultpick", "Deposit from backpack", FIST)?
        .text("Pick an item to deposit into the guild vault:")
        .when(bag.is_empty(), |s| {
            s.text("Your backpack has no items to deposit.")
        })
        .rows(bag, page, Place::GuildVaultPick, |(raw, count)| {
            let label = format!("{}, you have {count}", item_label(*raw));
            (label, Some(Step::Go(Place::GuildVaultPut(*raw))))
        })
        .back(Place::GuildVault(0)))
}

fn guild_vault_put(
    groups: &Groups,
    bag: &[(u32, u32)],
    account: AccountId,
    raw: u32,
) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let serial = g.serial();
    let held = bag.iter().find(|(id, _)| *id == raw).map_or(0, |(_, n)| *n);
    let name = item_label(raw);
    let s = Sheet::new("guildvaultput", &format!("Deposit {name}"), raw)?
        .text(format!("You have {held} {name}."))
        .when(held == 0, |s| {
            s.text("Pick something else from your backpack.")
        })
        .when(held > 0, |s| {
            let most = i64::from(held.min(200));
            s.with(|d| d.number("count", "Count", 1, 1, most)).submit(
                "deposit",
                "Deposit",
                Tone::Primary,
                format!("/guild vault put {raw} {{count}} @{serial}"),
            )
        });
    Ok(s.back(Place::GuildVaultPick(0)))
}

fn guild_contrib_pick(
    groups: &Groups,
    bag: &[(u32, u32)],
    account: AccountId,
    page: usize,
) -> ComfortResult<Sheet> {
    groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    Ok(
        Sheet::new("guildcontribpick", "Contribute from backpack", FIST)?
            .text(format!(
                "Pick an item to contribute ({} pts each):",
                super::ledger::league::POINTS_PER_ITEM
            ))
            .when(bag.is_empty(), |s| {
                s.text("Your backpack has no items to contribute.")
            })
            .rows(bag, page, Place::GuildContribPick, |(raw, count)| {
                let label = format!("{}, you have {count}", item_label(*raw));
                (label, Some(Step::Go(Place::GuildContribPut(*raw))))
            })
            .back(Place::GuildContributions(0)),
    )
}

fn guild_contrib_put(
    groups: &Groups,
    bag: &[(u32, u32)],
    account: AccountId,
    raw: u32,
) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let serial = g.serial();
    let held = bag.iter().find(|(id, _)| *id == raw).map_or(0, |(_, n)| *n);
    let name = item_label(raw);
    let s = Sheet::new("guildcontribput", &format!("Contribute {name}"), raw)?
        .text(format!(
            "You have {held} {name} ({} pts each).",
            super::ledger::league::POINTS_PER_ITEM
        ))
        .when(held == 0, |s| {
            s.text("Pick something else from your backpack.")
        })
        .when(held > 0, |s| {
            let most = i64::from(held.min(200));
            s.with(|d| d.number("count", "Count", 1, 1, most)).submit(
                "contribute",
                "Contribute",
                Tone::Primary,
                format!("/guild contribute {raw} {{count}} @{serial}"),
            )
        });
    Ok(s.back(Place::GuildContribPick(0)))
}

fn guild_create() -> ComfortResult<Sheet> {
    Ok(Sheet::new("guildcreate", "Create a guild", FIST)?
        .text("Choose a name (2 to 32 characters). You start as the leader.")
        .write("name", "Guild name", 2, 32)
        .submit(
            "create",
            "Create guild",
            Tone::Primary,
            "/guild create {name}",
        )
        .back(Place::Guild))
}

fn guild_invites(
    groups: &Groups,
    account: AccountId,
    page: usize,
    now: u64,
) -> ComfortResult<Sheet> {
    let invites = groups.invites_for(account, GroupKind::Guild, now);
    let mut s = Sheet::new("guildinvites", "Guild invitations", FIST)?
        .when(invites.is_empty(), |s| s.text("No open guild invitations."));
    let per_page = 4;
    let pages = invites.len().div_ceil(per_page).max(1);
    let page = page.min(pages - 1);
    for (n, (id, g, until)) in invites
        .iter()
        .skip(page * per_page)
        .take(per_page)
        .enumerate()
    {
        let left = crate::text::format::duration(until.saturating_sub(now));
        s = s
            .text(format!(
                "{} ({id}) - {} members, expires in {left}",
                escape_native(&g.name),
                g.members().len()
            ))
            .types(
                &format!("accept.{n}"),
                &format!("Accept {}", escape_native(&g.name)),
                Tone::Primary,
                format!("/guild accept {id}"),
            )
            .types(
                &format!("decline.{n}"),
                &format!("Decline {}", escape_native(&g.name)),
                Tone::Plain,
                format!("/guild decline {id}"),
            );
    }
    s = s.when(pages > 1, |s| {
        s.space()
            .text(format!("Page {} of {pages}", page + 1))
            .when(page + 1 < pages, |s| {
                s.go("next", "Next page", Place::GuildInvites(page + 1))
            })
            .when(page > 0, |s| {
                s.go("previous", "Previous page", Place::GuildInvites(page - 1))
            })
    });
    Ok(s.back(Place::Guild))
}

fn guild_members(
    groups: &Groups,
    names: &Names,
    account: AccountId,
    page: usize,
) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let all = sorted_members(g);
    let s = Sheet::new("guildmembers", "Guild members", FIST)?.rows(
        &all,
        page,
        Place::GuildMembers,
        |(id, rank)| {
            let own = if *id == account { " (you)" } else { "" };
            let label = format!("{}: {}{own}", names.show(*id), rank.name());
            (label, Some(Step::Go(Place::GuildMember(*id))))
        },
    );
    Ok(s.back(Place::Guild))
}

fn guild_member(
    groups: &Groups,
    names: &Names,
    viewer: AccountId,
    target: AccountId,
) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(viewer, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let serial = g.serial();
    let mine = g
        .rank_of(viewer)
        .ok_or_else(|| ComfortError::forbidden("not a member"))?;
    let theirs = g
        .rank_of(target)
        .ok_or_else(|| ComfortError::not_found("member is no longer in this guild"))?;
    let name = names.show(target);
    let mut s = Sheet::new("guildmember", &name, FIST)?.text(format!("Rank: {}", theirs.name()));
    if viewer == target {
        return Ok(s.back(Place::GuildMembers(0)));
    }
    if mine == Rank::Leader {
        s = s.space();
        if theirs == Rank::Member {
            s = s.types(
                "promote",
                "Make officer",
                Tone::Primary,
                format!("/guild rank {name} officer @{serial}"),
            );
        } else if theirs == Rank::Officer {
            s = s.types(
                "demote",
                "Make member",
                Tone::Plain,
                format!("/guild rank {name} member @{serial}"),
            );
        }
        s = s
            .types(
                "transfer",
                "Transfer leadership",
                Tone::Danger,
                format!("/guild transfer {name} @{serial}"),
            )
            .types(
                "kick",
                "Remove from guild",
                Tone::Danger,
                format!("/guild kick {name} @{serial}"),
            );
    } else if mine == Rank::Officer && theirs == Rank::Member {
        s = s.space().types(
            "kick",
            "Remove from guild",
            Tone::Danger,
            format!("/guild kick {name} @{serial}"),
        );
    } else {
        s = s.text("Only a higher rank can manage this member.");
    }
    Ok(s.back(Place::GuildMembers(0)))
}

fn guild_transfer(groups: &Groups, account: AccountId) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    if g.rank_of(account) != Some(Rank::Leader) {
        return Err(ComfortError::forbidden(
            "only the leader can transfer leadership",
        ));
    }
    let serial = g.serial();
    Ok(Sheet::new("guildtransfer", "Transfer leadership", FIST)?
        .with(|d| {
            d.notice(
                NoticeKind::Warning,
                "You will step down to officer as soon as leadership is transferred.",
            )
        })
        .write("player", "New leader's name", 3, 20)
        .submit(
            "transfer",
            "Transfer leadership",
            Tone::Danger,
            format!("/guild transfer {{player}} @{serial}"),
        )
        .back(Place::Guild))
}

fn guild_leave(groups: &Groups, account: AccountId) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
    let serial = g.serial();
    let note = if g.rank_of(account) == Some(Rank::Leader) {
        if g.members().len() == 1 {
            "You are the last member. Leaving will dissolve the guild."
        } else {
            "Leaving will promote the most senior remaining member to leader."
        }
    } else {
        "You will need a new invitation to rejoin."
    };
    Ok(Sheet::new("guildleave", "Leave guild", FIST)?
        .with(|d| d.notice(NoticeKind::Warning, note))
        .types(
            "leave",
            "Confirm leave",
            Tone::Danger,
            format!("/guild leave @{serial}"),
        )
        .back(Place::Guild))
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::Dir;
    use super::super::tests::connections;
    use super::*;

    struct Table {
        dir: Dir,
        slots: Connections,
        engine: ComfortEngine,
        store: Store,
        ids: [AccountId; 4],
        now: u64,
    }

    const NAMES: [&str; 4] = ["Alpha", "Bravo", "Charlie", "Delta"];

    async fn table() -> Result<Table> {
        let dir = Dir::new();
        let mut slots = connections().await?;
        let ledger = dir.open_with(ledger::Options::default()).await;
        let (store, ids) = Store::with(&ledger, NAMES).await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        let mut t = Table {
            dir,
            slots,
            engine: ComfortEngine::new(ComfortConfig::default())?,
            store,
            ids,
            now: ledger::now_ms(),
        };
        for i in 0..4 {
            t.enter(i)?;
        }
        Ok(t)
    }

    impl Table {
        fn enter(&mut self, slot: usize) -> Result<()> {
            let verified = Verified(self.ids[slot], NAMES[slot].into());
            let ticket = self.slots.admit(verified, Default::default(), 0).unwrap();
            let mut wire = b"\x02\0\0\0protocol|228\nltoken|".to_vec();
            wire.extend(ticket.expose_bytes());
            let state = self.engine.state_mut();
            self.slots.event(state, 1, slot, &[], 0)?;
            self.slots.event(state, 3, slot, &wire, 0)?;
            if let Some((player, _)) = self.slots.here(state, slot) {
                player::equip(state, player)?;
            }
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
    async fn guild_lifecycle_revoked_rights_expired_invites_and_restart() -> Result<()> {
        let mut t = table().await?;
        // Alpha creates a guild.
        let out = t.say(0, "/guild create Coral Reef").await;
        assert!(out.contains("Coral Reef (coral-reef) created"), "{out}");

        // Bravo cannot invite before joining.
        let out = t.say(1, "/guild invite Charlie").await;
        assert!(out.contains("not in a guild"), "{out}");

        // Alpha invites Bravo and Delta; Delta's invite will expire.
        assert!(t
            .say(0, "/guild invite Bravo")
            .await
            .contains("Invited Bravo"));
        assert!(t
            .say(0, "/guild invite Delta")
            .await
            .contains("Invited Delta"));
        assert!(t
            .say(1, "/guild accept coral-reef")
            .await
            .contains("You joined Coral Reef"));

        // Member Bravo cannot invite Charlie.
        assert!(t
            .say(1, "/guild invite Charlie")
            .await
            .contains("only officers"));

        // Promote Bravo to Officer -> can invite Charlie.
        assert!(t
            .say(0, "/guild rank Bravo officer")
            .await
            .contains("Bravo is now officer"));
        assert!(t
            .say(1, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));
        assert!(t
            .say(2, "/guild accept coral-reef")
            .await
            .contains("You joined Coral Reef"));

        // Demote Bravo back to Member -> revoked officer cannot kick Charlie.
        assert!(t
            .say(0, "/guild rank Bravo member")
            .await
            .contains("Bravo is now member"));
        assert!(t
            .say(1, "/guild kick Charlie")
            .await
            .contains("cannot remove"));

        // Advance time well past invite expiry -> Delta cannot accept expired invite.
        t.now += INVITE_MS + 60_000;
        let out = t.say(3, "/guild accept coral-reef").await;
        assert!(out.contains("no valid invitation"), "{out}");

        // Transfer leadership from Alpha to Bravo -> Alpha steps down to Officer.
        let out = t.say(0, "/guild transfer Bravo").await;
        assert!(out.contains("Bravo is now the leader"), "{out}");

        // Guild chat works for members.
        let chat = t.say(1, "/guild chat hello crew").await;
        assert!(chat.contains("[guild] Bravo: hello crew"), "{chat}");

        // Dialog pages render for members, leaders, and non-members.
        let out = t.say(1, "/guild").await;
        assert!(
            out.contains("Coral Reef") && out.contains("Your rank: leader"),
            "{out}"
        );
        let out = t.say(1, "/guild members").await;
        assert!(
            out.contains("Bravo: leader") && out.contains("Alpha: officer"),
            "{out}"
        );
        let out = t.say(3, "/guild list").await;
        assert!(out.contains("Coral Reef (coral-reef)"), "{out}");

        // Simulate restart: reopen ledger and reload Hub.
        drop(t.slots);
        let ledger = t.dir.open_with(ledger::Options::default()).await;
        let (stored, _) = ledger.groups().await?;
        let gid = DefId::parse("coral-reef")?;
        let g = stored.get(&gid)?;
        assert_eq!(g.leader(), Some(t.ids[1]));
        assert_eq!(g.rank_of(t.ids[0]), Some(Rank::Officer));
        assert_eq!(g.rank_of(t.ids[2]), Some(Rank::Member));
        assert_eq!(g.members().len(), 3);

        // Reload into a fresh table and verify leader leave succession + dissolve.
        let mut slots = connections().await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        t.slots = slots;
        t.engine = ComfortEngine::new(ComfortConfig::default())?;
        for i in 0..3 {
            t.enter(i)?;
        }
        // Bravo (Leader) leaves -> Officer Alpha becomes Leader.
        let out = t.say(1, "/guild leave").await;
        assert!(out.contains("You left Coral Reef"), "{out}");
        assert_eq!(
            t.slots.hub.groups.newest().get(&gid)?.leader(),
            Some(t.ids[0])
        );
        // Alpha leaves -> Member Charlie becomes Leader.
        let out = t.say(0, "/guild leave").await;
        assert!(out.contains("You left Coral Reef"), "{out}");
        assert_eq!(
            t.slots.hub.groups.newest().get(&gid)?.leader(),
            Some(t.ids[2])
        );
        // Charlie leaves -> guild dissolved.
        let out = t.say(2, "/guild leave").await;
        assert!(out.contains("dissolved"), "{out}");
        assert!(t.slots.hub.groups.newest().get(&gid).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn guild_vault_rights_revocation_receipts_and_restart() -> Result<()> {
        let mut t = table().await?;
        // Give Alpha and Bravo some Dirt via ledger purchase.
        let pack = ledger::Order {
            key: "pack",
            page: 1,
            goods: [(2, 10), (0, 0)],
            cost: 1,
            day: None,
        };
        t.slots.ledger.purchase(t.ids[0], pack).await?;
        t.slots
            .ledger
            .purchase(
                t.ids[1],
                ledger::Order {
                    key: "pack",
                    page: 2,
                    goods: [(2, 5), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;
        t.slots.sync(t.engine.state_mut(), t.ids[1]).await?;

        assert!(t
            .say(0, "/guild create Tide Vault")
            .await
            .contains("Tide Vault (tide-vault) created"));
        assert!(t
            .say(0, "/guild invite Bravo")
            .await
            .contains("Invited Bravo"));
        assert!(t
            .say(1, "/guild accept tide-vault")
            .await
            .contains("You joined Tide Vault"));

        // Non-member Charlie cannot deposit or view vault.
        assert!(t
            .say(2, "/guild vault put dirt 1")
            .await
            .contains("not in a guild"));
        assert!(t.say(2, "/guild vault").await.contains("not in a guild"));

        // Member Bravo can deposit, receives a receipt number.
        let dep = t.say(1, "/guild vault put dirt 4").await;
        assert!(
            dep.contains("Deposited 4 Dirt") && dep.contains("receipt #"),
            "{dep}"
        );

        // Under default Officer policy, Member Bravo cannot withdraw.
        let refused = t.say(1, "/guild vault take dirt 1").await;
        assert!(refused.contains("only officer or higher"), "{refused}");

        // Promote Bravo to Officer -> withdraw succeeds with a receipt.
        assert!(t
            .say(0, "/guild rank Bravo officer")
            .await
            .contains("Bravo is now officer"));
        let wit = t.say(1, "/guild vault take dirt 2").await;
        assert!(
            wit.contains("Withdrew 2 Dirt") && wit.contains("receipt #"),
            "{wit}"
        );

        // Revoke Bravo back to Member -> immediate withdrawal refusal (stale rights rejected).
        assert!(t
            .say(0, "/guild rank Bravo member")
            .await
            .contains("Bravo is now member"));
        let revoked = t.say(1, "/guild vault take dirt 1").await;
        assert!(revoked.contains("only officer or higher"), "{revoked}");

        // Non-leader cannot change vault policy; leader can relax to Member and tighten to Leader.
        assert!(t
            .say(1, "/guild vault policy member")
            .await
            .contains("only the leader"));
        assert!(t
            .say(0, "/guild vault policy member")
            .await
            .contains("require member or higher"));
        assert!(t
            .say(1, "/guild vault take dirt 1")
            .await
            .contains("Withdrew 1 Dirt"));
        assert!(t
            .say(0, "/guild vault policy leader")
            .await
            .contains("require leader or higher"));
        assert!(t
            .say(1, "/guild vault take dirt 1")
            .await
            .contains("only leader or higher"));

        // Vault dialog and receipt log render expected items and receipts.
        let view = t.say(0, "/guild vault").await;
        assert!(
            view.contains("Withdraw rank: leader") && view.contains("Dirt (id 2): 1"),
            "{view}"
        );
        let log = t.say(0, "/guild vault log").await;
        assert!(
            log.contains("Bravo deposited 4 Dirt") && log.contains("Bravo withdrew 2 Dirt"),
            "{log}"
        );

        // Simulate restart: verify vault contents, policy, and receipt log persisted.
        drop(t.slots);
        let ledger = t.dir.open_with(ledger::Options::default()).await;
        let (stored, _) = ledger.groups().await?;
        let gid = DefId::parse("tide-vault")?;
        let g = stored.get(&gid)?;
        assert_eq!(g.vault_withdraw_rank(), Rank::Leader);
        assert_eq!(g.vault_log().len(), 3);
        assert_eq!(
            ledger.vault_contents_of(g.serial(), g.vault()).await,
            vec![(2, 1)]
        );

        // Last member cannot dissolve guild while vault is non-empty.
        let mut slots = connections().await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        t.slots = slots;
        t.engine = ComfortEngine::new(ComfortConfig::default())?;
        for i in 0..2 {
            t.enter(i)?;
        }
        assert!(t
            .say(1, "/guild leave")
            .await
            .contains("You left Tide Vault"));
        assert!(t
            .say(0, "/guild leave")
            .await
            .contains("empty the guild vault"));
        assert!(t
            .say(0, "/guild vault take dirt 1")
            .await
            .contains("Withdrew 1 Dirt"));
        assert!(t.say(0, "/guild leave").await.contains("dissolved"));
        Ok(())
    }

    #[tokio::test]
    async fn stale_dialog_page_is_refused_after_changing_guilds() -> Result<()> {
        let mut t = table().await?;
        assert!(t
            .say(0, "/guild create Reef One")
            .await
            .contains("Reef One (reef-one) created"));
        assert!(t
            .say(1, "/guild create Reef Two")
            .await
            .contains("Reef Two (reef-two) created"));
        assert!(t
            .say(0, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));
        assert!(t
            .say(1, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));
        assert!(t
            .say(2, "/guild accept reef-one")
            .await
            .contains("You joined Reef One"));

        // Charlie opens Leave guild while in Reef One.
        let leave_sheet = t
            .slots
            .guild_page(
                &Names::default(),
                Vec::new(),
                t.ids[2],
                &Place::GuildLeave,
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = leave_sheet.finish()? else {
            panic!("expected menu view");
        };
        let old_leave_cmd = match &steps["leave"] {
            Step::Type(cmd) => cmd.clone(),
            other => panic!("expected Type action, got {other:?}"),
        };

        // Charlie leaves Reef One and joins Reef Two.
        assert!(t.say(2, "/guild leave").await.contains("You left Reef One"));
        assert!(t
            .say(2, "/guild accept reef-two")
            .await
            .contains("You joined Reef Two"));

        // Pressing the old Leave guild button must be refused and keep Charlie in Reef Two.
        let out = t.say(2, &old_leave_cmd).await;
        assert!(out.contains("no longer in that guild"), "{out}");
        let gid = DefId::parse("reef-two")?;
        assert!(t
            .slots
            .hub
            .groups
            .newest()
            .get(&gid)?
            .members()
            .contains_key(&t.ids[2]));
        Ok(())
    }

    #[tokio::test]
    async fn guild_join_and_leave_notify_all_members_not_only_leader() -> Result<()> {
        let mut t = table().await?;
        assert!(t
            .say(0, "/guild create Coral Crew")
            .await
            .contains("Coral Crew (coral-crew) created"));
        assert!(t
            .say(0, "/guild invite Bravo")
            .await
            .contains("Invited Bravo"));
        assert!(t
            .say(1, "/guild accept coral-crew")
            .await
            .contains("You joined Coral Crew"));
        assert!(t
            .say(0, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));

        // Charlie joins: non-leader member Bravo must also be notified.
        t.now += 1_000;
        let state = t.engine.state_mut();
        let _ = t
            .slots
            .typed(
                &t.store,
                state,
                2,
                t.ids[2],
                "/guild accept coral-crew",
                t.now,
            )
            .await?;
        t.slots.save_records(true).await;
        let bravo_join = t.slots.hub.take_for(1);
        let mut frames = observers::Frames::default();
        t.slots.hub.drain(&mut frames);
        assert!(
            bravo_join.contains("Charlie joined Coral Crew"),
            "Bravo missed join notice: {bravo_join}"
        );

        // Charlie leaves: non-leader member Bravo must also be notified.
        t.now += 1_000;
        let state = t.engine.state_mut();
        let _ = t
            .slots
            .typed(&t.store, state, 2, t.ids[2], "/guild leave", t.now)
            .await?;
        t.slots.save_records(true).await;
        let bravo_leave = t.slots.hub.take_for(1);
        assert!(
            bravo_leave.contains("Charlie left Coral Crew"),
            "Bravo missed leave notice: {bravo_leave}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn crash_after_first_vault_deposit_keeps_items_and_receipts() -> Result<()> {
        let mut t = table().await?;
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(2, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;
        assert!(t
            .say(0, "/guild create Crash Vault")
            .await
            .contains("Crash Vault (crash-vault) created"));

        // Deposit 4 Dirt and flush ONLY the ledger (simulate crash before Document<Groups> saves).
        t.now += 1_000;
        let state = t.engine.state_mut();
        let _ = t
            .slots
            .typed(
                &t.store,
                state,
                0,
                t.ids[0],
                "/guild vault put dirt 4",
                t.now,
            )
            .await?;
        assert!(t.slots.ledger.store_edits().await.is_empty());
        // Crash before confirm_edits / save_records can persist Group.vault or Group.vault_log!
        drop(t.slots);

        // Restart from disk.
        let ledger = t.dir.open_with(ledger::Options::default()).await;
        t.store = Store(ledger.records());
        let mut slots = connections().await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        t.slots = slots;
        t.engine = ComfortEngine::new(ComfortConfig::default())?;
        t.enter(0)?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;

        // Vault must still show the 4 Dirt, the receipt must appear in log, and Alpha can withdraw it.
        let view = t.say(0, "/guild vault").await;
        assert!(view.contains("Dirt (id 2): 4"), "{view}");
        let log = t.say(0, "/guild vault log").await;
        assert!(log.contains("Alpha deposited 4 Dirt"), "{log}");
        let wit = t.say(0, "/guild vault take dirt 4").await;
        assert!(wit.contains("Withdrew 4 Dirt"), "{wit}");
        Ok(())
    }

    #[tokio::test]
    async fn guild_contributions_freeze_membership_hit_milestones_and_survive_crash() -> Result<()>
    {
        let mut t = table().await?;
        for (i, page) in [(0, 1), (2, 2)] {
            t.slots
                .ledger
                .purchase(
                    t.ids[i],
                    ledger::Order {
                        key: "pack",
                        page,
                        goods: [(2, 20), (0, 0)],
                        cost: 1,
                        day: None,
                    },
                )
                .await?;
            t.slots.sync(t.engine.state_mut(), t.ids[i]).await?;
        }

        assert!(t
            .say(0, "/guild create Reef One")
            .await
            .contains("Reef One (reef-one) created"));
        assert!(t
            .say(1, "/guild create Reef Two")
            .await
            .contains("Reef Two (reef-two) created"));
        assert!(t
            .say(0, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));
        assert!(t
            .say(1, "/guild invite Charlie")
            .await
            .contains("Invited Charlie"));
        assert!(t
            .say(2, "/guild accept reef-one")
            .await
            .contains("You joined Reef One"));

        // Non-member Delta cannot contribute or view contributions.
        assert!(t
            .say(3, "/guild contribute dirt 1")
            .await
            .contains("not in a guild"));
        assert!(t
            .say(3, "/guild contributions")
            .await
            .contains("not in a guild"));

        // Charlie contributes 6 Dirt (60 pts) to Reef One -> frozen to reef-one.
        let c1 = t.say(2, "/guild contribute dirt 6").await;
        assert!(
            c1.contains("Contributed 6 Dirt (+60 pts") && c1.contains("Guild total: 60 pts"),
            "{c1}"
        );

        // Alpha contributes 4 Dirt (40 pts) -> crosses 100-pt milestone.
        let c2 = t.say(0, "/guild contribute dirt 4").await;
        assert!(
            c2.contains("Guild total: 100 pts") && c2.contains("Milestone reached: 100"),
            "{c2}"
        );

        // Gameplay deed (harvesting a tree) adds +5 pts to Reef One.
        t.now += 1_000;
        let world = WorldId::parse("FIELD")?;
        t.slots
            .did(t.ids[0], &world, super::missions::Deed::Harvested(3), t.now);
        t.slots.save_records(true).await;
        let gid1 = DefId::parse("reef-one")?;
        let s1 = t.slots.hub.groups.newest().get(&gid1)?.serial();
        assert_eq!(t.slots.hub.league.newest().standing(s1).unwrap().total, 105);

        // Charlie opens D060 while in Reef One, then switches to Reef Two.
        let sheet = t
            .slots
            .guild_page(
                &Names::default(),
                Vec::new(),
                t.ids[2],
                &Place::GuildContributions(0),
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = sheet.finish()? else {
            panic!("expected menu view");
        };
        let stale_cmd = match &steps["contribute"] {
            Step::Type(cmd) => cmd.replace("{item}", "dirt").replace("{count}", "1"),
            other => panic!("expected Type action, got {other:?}"),
        };

        assert!(t.say(2, "/guild leave").await.contains("You left Reef One"));
        assert!(t
            .say(2, "/guild accept reef-two")
            .await
            .contains("You joined Reef Two"));

        // Both stale dialog button and direct command to Reef Two are refused; no items lost.
        let before_bag = t.slots.ledger.bag(t.ids[2]).await?.0;
        assert!(t
            .say(2, &stale_cmd)
            .await
            .contains("locked to another guild"));
        assert!(t
            .say(2, "/guild contribute dirt 2")
            .await
            .contains("locked to another guild"));
        assert_eq!(t.slots.ledger.bag(t.ids[2]).await?.0, before_bag);

        // Gameplay deeds by frozen Charlie do not credit Reef Two.
        t.now += 1_000;
        t.slots
            .did(t.ids[2], &world, super::missions::Deed::Harvested(3), t.now);
        t.slots.save_records(true).await;
        let gid2 = DefId::parse("reef-two")?;
        let s2 = t.slots.hub.groups.newest().get(&gid2)?.serial();
        assert!(t.slots.hub.league.newest().standing(s2).is_none());

        // Contributions dialog for Charlie in Reef Two shows frozen warning.
        let view_frozen = t.say(2, "/guild contributions").await;
        assert!(
            view_frozen.contains("frozen to guild Reef One"),
            "{view_frozen}"
        );

        // Crash test: Alpha contributes 3 Dirt (30 pts), flush ONLY ledger, drop before confirm_edits.
        t.now += 1_000;
        let state = t.engine.state_mut();
        let _ = t
            .slots
            .typed(
                &t.store,
                state,
                0,
                t.ids[0],
                "/guild contribute dirt 3",
                t.now,
            )
            .await?;
        assert!(t.slots.ledger.store_edits().await.is_empty());
        drop(t.slots);

        // Restart: Hub::load reconciles the ledger receipt into GuildLeague without double-counting.
        let ledger = t.dir.open_with(ledger::Options::default()).await;
        let mut slots = connections().await?;
        slots.hub = hub::Hub::new(hub::Features {
            social: true,
            ..hub::Features::default()
        })?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        slots.save_records(true).await;
        let standing = slots.hub.league.newest().standing(s1).unwrap();
        assert_eq!(standing.total, 135, "105 + 30 reconciled from ledger");
        assert_eq!(slots.hub.league.newest().frozen_guild(t.ids[2]), Some(s1));
        Ok(())
    }

    #[tokio::test]
    async fn recreated_guild_with_same_name_does_not_inherit_old_vault_or_log() -> Result<()> {
        let mut t = table().await?;
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(2, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;

        assert!(t
            .say(0, "/guild create Tide")
            .await
            .contains("Tide (tide) created"));
        assert!(t
            .say(0, "/guild vault put dirt 4")
            .await
            .contains("Deposited 4 Dirt"));
        assert!(t
            .say(0, "/guild vault take dirt 4")
            .await
            .contains("Withdrew 4 Dirt"));
        assert!(t.say(0, "/guild leave").await.contains("dissolved"));

        // Charlie creates a brand-new guild with the exact same name.
        assert!(t
            .say(2, "/guild create Tide")
            .await
            .contains("Tide (tide) created"));
        let log = t.say(2, "/guild vault log").await;
        assert!(
            log.contains("No vault transactions yet.") && !log.contains("Alpha"),
            "new guild must not inherit old vault log: {log}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn recreated_guild_with_same_name_does_not_inherit_old_contributions() -> Result<()> {
        let mut t = table().await?;
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(2, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;

        assert!(t
            .say(0, "/guild create Tide")
            .await
            .contains("Tide (tide) created"));
        assert!(t
            .say(0, "/guild contribute dirt 5")
            .await
            .contains("Guild total: 50 pts"));
        assert!(t.say(0, "/guild leave").await.contains("dissolved"));

        // Charlie creates a new guild named Tide in the same cycle.
        assert!(t
            .say(2, "/guild create Tide")
            .await
            .contains("Tide (tide) created"));
        let view = t.say(2, "/guild contributions").await;
        assert!(
            view.contains("Total: 0 pts") && !view.contains("Alpha"),
            "new guild must not inherit old cycle contributions: {view}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn vault_and_contribute_accept_two_word_item_names() -> Result<()> {
        let mut t = table().await?;
        // Item 14 is "Cave Background".
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(14, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;
        assert!(t
            .say(0, "/guild create Coral")
            .await
            .contains("Coral (coral) created"));

        let dep = t.say(0, "/guild vault put cave background 3").await;
        assert!(dep.contains("Deposited 3 Cave Background"), "{dep}");
        let wit = t.say(0, "/guild vault take cave background 2").await;
        assert!(wit.contains("Withdrew 2 Cave Background"), "{wit}");
        let con = t.say(0, "/guild contribute cave background 2").await;
        assert!(con.contains("Contributed 2 Cave Background"), "{con}");
        Ok(())
    }

    #[tokio::test]
    async fn vault_survives_ledger_receipt_archiving() -> Result<()> {
        let mut t = table().await?;
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(2, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;
        assert!(t
            .say(0, "/guild create Reef Archive")
            .await
            .contains("Reef Archive (reef-archive) created"));
        assert!(t
            .say(0, "/guild vault put dirt 4")
            .await
            .contains("Deposited 4 Dirt"));

        // Archive all ledger receipts (simulating ledger receipt pruning).
        t.slots.ledger.archive_receipts(0).await;

        let view = t.say(0, "/guild vault").await;
        assert!(
            view.contains("Dirt (id 2): 4"),
            "vault contents vanished after receipt archive: {view}"
        );
        let log = t.say(0, "/guild vault log").await;
        assert!(
            log.contains("Alpha deposited 4 Dirt"),
            "vault log vanished after receipt archive: {log}"
        );
        let wit = t.say(0, "/guild vault take dirt 2").await;
        assert!(
            wit.contains("Withdrew 2 Dirt"),
            "vault withdrawal failed after receipt archive: {wit}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn vault_and_contrib_backpack_pickers_submit_by_item_id() -> Result<()> {
        let mut t = table().await?;
        t.slots
            .ledger
            .purchase(
                t.ids[0],
                ledger::Order {
                    key: "pack",
                    page: 1,
                    goods: [(14, 10), (0, 0)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        t.slots.sync(t.engine.state_mut(), t.ids[0]).await?;
        assert!(t
            .say(0, "/guild create Picker Reef")
            .await
            .contains("Picker Reef (picker-reef) created"));

        let bag = vec![(14, 10)];
        let pick = t
            .slots
            .guild_page(
                &Names::default(),
                bag.clone(),
                t.ids[0],
                &Place::GuildVaultPick(0),
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = pick.finish()? else {
            panic!("expected menu");
        };
        assert!(steps
            .values()
            .any(|s| matches!(s, Step::Go(Place::GuildVaultPut(14)))));

        let put = t
            .slots
            .guild_page(
                &Names::default(),
                bag.clone(),
                t.ids[0],
                &Place::GuildVaultPut(14),
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = put.finish()? else {
            panic!("expected menu");
        };
        let Step::Type(put_cmd) = &steps["deposit"] else {
            panic!("expected deposit command");
        };
        let dep = t.say(0, &put_cmd.replace("{count}", "4")).await;
        assert!(dep.contains("Deposited 4 Cave Background"), "{dep}");

        let take = t
            .slots
            .guild_page(
                &Names::default(),
                bag.clone(),
                t.ids[0],
                &Place::GuildVaultTake(14),
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = take.finish()? else {
            panic!("expected menu");
        };
        let Step::Type(take_cmd) = &steps["withdraw"] else {
            panic!("expected withdraw command");
        };
        let wit = t.say(0, &take_cmd.replace("{count}", "2")).await;
        assert!(wit.contains("Withdrew 2 Cave Background"), "{wit}");

        let cput = t
            .slots
            .guild_page(
                &Names::default(),
                vec![(14, 8)],
                t.ids[0],
                &Place::GuildContribPut(14),
                t.now,
            )
            .await
            .unwrap()?;
        let (_, cards::View::Menu(steps)) = cput.finish()? else {
            panic!("expected menu");
        };
        let Step::Type(contrib_cmd) = &steps["contribute"] else {
            panic!("expected contribute command");
        };
        let con = t.say(0, &contrib_cmd.replace("{count}", "3")).await;
        assert!(con.contains("Contributed 3 Cave Background"), "{con}");
        Ok(())
    }
}
