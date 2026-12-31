//! Guild membership commands and dialog pages (R07.01).
//!
//! All changes are validated against the newest `Groups` record and stored
//! through `Document<Groups>` beside the simulation. Players are notified only
//! once the change is persisted.
use super::cards::FIST;
use super::hub::{say, Ask, Reply};
use super::menus::{Place, Sheet, Step};
use super::questions::Names;
use super::records::Follow;
use super::*;
use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use crate::commands::{Argument, Command as Definition};
use crate::dialogs::{NoticeKind, Tone};
use crate::social::{Channel, Group, GroupKind, Groups, Rank};
use crate::text::escape_native;

/// How long a guild invitation stays valid (24 hours).
const INVITE_MS: u64 = 24 * 60 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Create(String),
    Invite(String),
    Accept(String),
    Decline(String),
    Leave,
    Kick(String),
    Rank(String, Rank),
    Transfer(String),
    Chat(String),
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

pub(super) fn commands() -> Definitions {
    let player = || Argument::word("player");
    let guild_id = || Argument::word("guild");
    let roles = ["member", "officer"];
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
        sub("invite", "Invite a player to your guild", [player()], |c| {
            Ok(Ask::Guild(Act::Invite(c.text("player")?.into())))
        }),
        sub("accept", "Accept a guild invitation", [guild_id()], |c| {
            Ok(Ask::Guild(Act::Accept(c.text("guild")?.into())))
        }),
        sub("decline", "Decline a guild invitation", [guild_id()], |c| {
            Ok(Ask::Guild(Act::Decline(c.text("guild")?.into())))
        }),
        sub("kick", "Remove a lower-ranked member", [player()], |c| {
            Ok(Ask::Guild(Act::Kick(c.text("player")?.into())))
        }),
        sub(
            "rank",
            "Set a member's rank",
            [player(), Argument::one_of("rank", &roles)],
            |c| {
                let rank = match c.text("rank")? {
                    "officer" => Rank::Officer,
                    _ => Rank::Member,
                };
                Ok(Ask::Guild(Act::Rank(c.text("player")?.into(), rank)))
            },
        ),
        sub(
            "transfer",
            "Hand leadership to another member",
            [player()],
            |c| Ok(Ask::Guild(Act::Transfer(c.text("player")?.into()))),
        ),
        sub("leave", "Leave your guild", [], |_| {
            Ok(Ask::Guild(Act::Leave))
        }),
        sub(
            "chat",
            "Speak to your guild",
            [Argument::text("text")],
            |c| Ok(Ask::Guild(Act::Chat(c.text("text")?.into()))),
        ),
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

impl Connections {
    pub(super) async fn act_on_guild(
        &mut self,
        names: &Names,
        state: &EngineState,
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

        let mut next = self.hub.groups.newest().clone();
        let mut notice = None;
        let me = self.name_of(slot);

        let reply = match act {
            Act::Chat(_) => unreachable!(),
            Act::Create(name) => {
                let name = name.trim();
                let id = Groups::slug_for(name)?;
                next.create(id.clone(), GroupKind::Guild, name, account)?;
                format!(
                    "Guild {} ({id}) created. You are the leader.",
                    escape_native(name)
                )
            }
            Act::Invite(target_name) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                next.invite_at(&gid, account, target, now, now.saturating_add(INVITE_MS))?;
                if !self.hub.relations.newest().ignores(target, account) {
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
                let leader = g.leader();
                next.accept(&gid, account, now)?;
                if let Some(leader) = leader.filter(|l| *l != account) {
                    notice = Some((leader, format!("{me} joined {}.", escape_native(&gname))));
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
            Act::Kick(target_name) => {
                let (target, shown) = names.account(&target_name)?;
                if target == account {
                    return Err(ComfortError::validation(
                        "use /guild leave to leave your guild",
                    ));
                }
                let (gid, gname) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                next.remove(&gid, account, target)?;
                notice = Some((
                    target,
                    format!("You were removed from {}.", escape_native(&gname)),
                ));
                format!("Removed {shown} from {}.", escape_native(&gname))
            }
            Act::Rank(target_name, rank) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                next.set_rank(&gid, account, target, rank)?;
                notice = Some((
                    target,
                    format!(
                        "Your rank in {} is now {}.",
                        escape_native(&gname),
                        rank.name()
                    ),
                ));
                format!(
                    "{shown} is now {} in {}.",
                    rank.name(),
                    escape_native(&gname)
                )
            }
            Act::Transfer(target_name) => {
                let (target, shown) = names.account(&target_name)?;
                let (gid, gname) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| (id.clone(), g.name.clone()))
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                next.set_rank(&gid, account, target, Rank::Leader)?;
                notice = Some((
                    target,
                    format!("You are now the leader of {}.", escape_native(&gname)),
                ));
                format!(
                    "{shown} is now the leader of {}. You are now officer.",
                    escape_native(&gname)
                )
            }
            Act::Leave => {
                let (gid, gname, was_leader) = next
                    .of(account, GroupKind::Guild)
                    .map(|(id, g)| {
                        (
                            id.clone(),
                            g.name.clone(),
                            g.rank_of(account) == Some(Rank::Leader),
                        )
                    })
                    .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
                next.remove(&gid, account, account)?;
                match next.get(&gid).ok() {
                    Some(remaining) => {
                        if was_leader {
                            if let Some(heir) = remaining.leader() {
                                notice = Some((
                                    heir,
                                    format!(
                                        "{me} left {}. You are now the leader.",
                                        escape_native(&gname)
                                    ),
                                ));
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

    pub(super) fn guild_page(
        &self,
        names: &Names,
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
            let s = Sheet::new("guild", &escape_native(&g.name), FIST)?
                .text(format!("ID: {gid}"))
                .text(format!("Your rank: {}", rank.name()))
                .text(format!("Members: {count} / {cap}"))
                .space()
                .go("members", "Members", Place::GuildMembers(0))
                .go("directory", "All guilds", Place::Guilds(0))
                .when(rank >= Rank::Officer, |s| {
                    s.space().write("player", "Invite a player", 3, 20).submit(
                        "invite",
                        "Send invite",
                        Tone::Primary,
                        "/guild invite {player}",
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
                format!("/guild rank {name} officer"),
            );
        } else if theirs == Rank::Officer {
            s = s.types(
                "demote",
                "Make member",
                Tone::Plain,
                format!("/guild rank {name} member"),
            );
        }
        s = s
            .types(
                "transfer",
                "Transfer leadership",
                Tone::Danger,
                format!("/guild transfer {name}"),
            )
            .types(
                "kick",
                "Remove from guild",
                Tone::Danger,
                format!("/guild kick {name}"),
            );
    } else if mine == Rank::Officer && theirs == Rank::Member {
        s = s.space().types(
            "kick",
            "Remove from guild",
            Tone::Danger,
            format!("/guild kick {name}"),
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
            "/guild transfer {player}",
        )
        .back(Place::Guild))
}

fn guild_leave(groups: &Groups, account: AccountId) -> ComfortResult<Sheet> {
    let (_, g) = groups
        .of(account, GroupKind::Guild)
        .ok_or_else(|| ComfortError::forbidden("you are not in a guild"))?;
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
        .types("leave", "Confirm leave", Tone::Danger, "/guild leave")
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
            self.slots.writers[slot] = Some(self.ids[slot]);
            self.slots.native_names[slot] = Some(NAMES[slot].into());
            Ok(())
        }
        async fn say(&mut self, slot: usize, line: &str) -> String {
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
}
