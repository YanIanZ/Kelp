//! Chat channels: who may speak, what is allowed, and who hears it.
use super::{GroupKind, Groups, Moderation, Relations, SanctionKind};
use crate::base::{ComfortError, ComfortResult, Cooldowns, PermissionId, PlayerId, RateLimiter};
use crate::messages::{Audience, Message, MessageKind, Recipient};
use crate::permissions::Permissions;
use crate::text::{normalize, RichText, TextRules};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Channel {
    /// Everyone in the speaker's world.
    World,
    /// Everyone within a radius.
    Local(f32),
    Global,
    Group(GroupKind),
    Private(PlayerId),
    /// Speakers and listeners need the permission.
    Staff(PermissionId),
}

/// Words that are masked. Matching ignores case and separators inside words, but
/// respects word boundaries, so that harmless longer words stay readable.
#[derive(Clone, Debug, Default)]
pub struct WordFilter(Vec<String>);

impl WordFilter {
    pub fn new<S: AsRef<str>>(words: impl IntoIterator<Item = S>) -> ComfortResult<Self> {
        let words: Vec<_> = words.into_iter().map(|w| normalize(w.as_ref())).collect();
        if words.len() > 10_000
            || words
                .iter()
                .any(|w| w.is_empty() || !w.chars().all(char::is_alphanumeric))
        {
            return Err(ComfortError::validation("filter words must be plain words"));
        }
        Ok(Self(words))
    }
    /// Replaces matches with asterisks of the same length.
    pub fn mask(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while !rest.is_empty() {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let (word, tail) = rest.split_at(end);
            let folded: String = word
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            if self.0.contains(&folded) {
                out.extend(word.chars().map(|_| '*'));
            } else {
                out.push_str(word);
            }
            let next = tail
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(tail.len());
            out.push_str(&tail[..next]);
            rest = &tail[next..];
        }
        out
    }
}

/// State chat rules depend on.
pub struct ChatContext<'a> {
    pub permissions: &'a Permissions,
    pub moderation: &'a Moderation,
    pub relations: &'a Relations,
    pub groups: &'a Groups,
    /// Everyone connected.
    pub online: &'a [Recipient],
    pub now: u64,
}

/// Accepted message, ready for [`Outbox::send`](crate::messages::Outbox::send).
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub audience: Audience,
    pub message: Message,
}

pub struct Chat {
    rules: TextRules,
    filter: WordFilter,
    limiter: RateLimiter<PlayerId>,
    repeats: Cooldowns<(PlayerId, String)>,
    slow: BTreeMap<&'static str, u64>,
    slowed: Cooldowns<(PlayerId, &'static str)>,
}

/// The same text again within this time is refused.
const REPEAT_MS: u64 = 10_000;

impl Channel {
    /// Name used for slow mode.
    pub fn name(&self) -> &'static str {
        match self {
            Self::World => "world",
            Self::Local(_) => "local",
            Self::Global => "global",
            Self::Group(_) => "group",
            Self::Private(_) => "private",
            Self::Staff(_) => "staff",
        }
    }
}

impl Chat {
    pub fn new(filter: WordFilter) -> ComfortResult<Self> {
        Ok(Self {
            rules: TextRules::line(1, 200),
            filter,
            limiter: RateLimiter::new(5, 1500, 100_000)?,
            repeats: Cooldowns::new(100_000),
            slow: BTreeMap::new(),
            slowed: Cooldowns::new(100_000),
        })
    }
    /// Minimum time between two messages of a player in a channel. Zero ends it.
    pub fn slow_mode(&mut self, channel: &Channel, ms: u64) {
        if ms == 0 {
            self.slow.remove(channel.name());
        } else {
            self.slow.insert(channel.name(), ms);
        }
    }

    /// Checks a message and decides who receives it. Players who ignore the
    /// speaker are left out without the speaker being told.
    pub fn speak(
        &mut self,
        ctx: &ChatContext,
        speaker: PlayerId,
        channel: &Channel,
        text: &str,
    ) -> ComfortResult<Spoken> {
        let find = |id: PlayerId| ctx.online.iter().find(|r| r.player == id);
        let me = find(speaker).ok_or_else(|| ComfortError::not_found("speaker is offline"))?;
        if let Some(mute) = ctx
            .moderation
            .active(me.account, SanctionKind::Mute, ctx.now)
        {
            return Err(ComfortError::forbidden(match mute.until {
                Some(t) => format!(
                    "you are muted for {}",
                    crate::text::format::duration(t.saturating_sub(ctx.now))
                ),
                None => "you are muted".into(),
            }));
        }
        let text = text.trim();
        self.rules.check(text)?;
        let here = me
            .location
            .as_ref()
            .ok_or_else(|| ComfortError::conflict("enter a world first"));
        let audience = match channel {
            Channel::World => Audience::world(&here?.world),
            Channel::Local(radius) => {
                let here = here?;
                Audience::nearby(&here.world, here.position, radius.clamp(0.0, 64.0))
            }
            Channel::Global => Audience::All,
            Channel::Group(kind) => {
                let (_, group) = ctx
                    .groups
                    .of(me.account, *kind)
                    .ok_or_else(|| ComfortError::not_found("you are not in a group"))?;
                Audience::group(
                    ctx.online
                        .iter()
                        .filter(|r| group.members().contains_key(&r.account))
                        .map(|r| r.player),
                )
            }
            Channel::Private(to) => {
                find(*to).ok_or_else(|| ComfortError::not_found("player is offline"))?;
                Audience::group([speaker, *to])
            }
            Channel::Staff(permission) => {
                let audience = Audience::permission(permission.clone());
                if !audience.includes(me, ctx.permissions, ctx.now) {
                    // Same answer as for a channel that does not exist.
                    return Err(ComfortError::not_found("no such channel"));
                }
                audience
            }
        };
        // Limits come last, so that a refused message does not count.
        let repeat = (speaker, normalize(text));
        if self.repeats.remaining(&repeat, ctx.now) > 0 {
            return Err(ComfortError::rate_limited("you just said that"));
        }
        if let Some(ms) = self.slow.get(channel.name()) {
            self.slowed
                .start((speaker, channel.name()), ctx.now, *ms)
                .map_err(|_| ComfortError::rate_limited("this channel is in slow mode"))?;
        }
        if !self.limiter.allow(&speaker, ctx.now) {
            return Err(ComfortError::rate_limited("too many messages, slow down"));
        }
        self.repeats.start(repeat, ctx.now, REPEAT_MS)?;
        let kind = match channel {
            Channel::Private(_) => MessageKind::Private { from: speaker },
            _ => MessageKind::Chat { from: speaker },
        };
        let deaf = ctx
            .online
            .iter()
            .filter(|r| r.player != speaker && ctx.relations.ignores(r.account, me.account))
            .map(|r| r.player);
        Ok(Spoken {
            audience: audience.except(deaf),
            message: Message::new(kind, RichText::new(self.filter.mask(text))),
        })
    }
    /// Call on disconnect.
    pub fn forget(&mut self, player: PlayerId) {
        self.limiter.forget(&player);
    }
}
