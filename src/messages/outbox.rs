use super::{Audience, Message, Priority, Recipient};
use crate::base::{ComfortResult, PermissionId, PlayerId, RateLimiter, Vec2, WorldId};
use crate::permissions::Permissions;
use std::collections::{BTreeMap, VecDeque};

/// What happened to one send, summed over recipients.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub queued: usize,
    /// Replaced an equal, still queued message.
    pub replaced: usize,
    /// Did not fit and was not important enough to displace another.
    pub dropped: usize,
    /// The sender exceeded their limit. Nobody received the message.
    pub rate_limited: bool,
}

/// Bounded queue per player. A transport adapter drains it once per tick.
pub struct Outbox {
    queues: BTreeMap<PlayerId, VecDeque<Message>>,
    capacity: usize,
    senders: RateLimiter<PlayerId>,
}

impl Outbox {
    /// `capacity` messages per player. Players may send `burst` messages at once
    /// and one more every `refill_ms`.
    pub fn new(capacity: usize, burst: u32, refill_ms: u64) -> ComfortResult<Self> {
        Ok(Self {
            queues: BTreeMap::new(),
            capacity: capacity.max(1),
            senders: RateLimiter::new(burst, refill_ms, 100_000)?,
        })
    }

    /// Queues a message for everyone in the audience.
    pub fn send(
        &mut self,
        audience: &Audience,
        message: &Message,
        online: impl Iterator<Item = Recipient>,
        permissions: &Permissions,
        now: u64,
    ) -> Delivery {
        let mut result = Delivery::default();
        if let Some(from) = message.kind.sender() {
            if !self.senders.allow(&from, now) {
                result.rate_limited = true;
                return result;
            }
        }
        for r in online.filter(|r| audience.includes(r, permissions, now)) {
            let queue = self.queues.entry(r.player).or_default();
            let same = |m: &Message| message.dedupe.is_some() && m.dedupe == message.dedupe;
            if let Some(old) = queue.iter_mut().find(|m| same(m)) {
                *old = message.clone();
                result.replaced += 1;
                continue;
            }
            if queue.len() >= self.capacity {
                queue.retain(|m| m.expires_at.is_none_or(|t| now < t));
            }
            if queue.len() >= self.capacity {
                // Displace the oldest message of the lowest priority.
                let weakest = queue
                    .iter()
                    .enumerate()
                    .min_by_key(|(i, m)| (m.priority, *i))
                    .map(|(i, m)| (i, m.priority));
                match weakest {
                    Some((i, p)) if p < message.priority => drop(queue.remove(i)),
                    _ => {
                        result.dropped += 1;
                        continue;
                    }
                }
            }
            queue.push_back(message.clone());
            result.queued += 1;
        }
        result
    }

    /// Next messages for a player: high priority first, otherwise in order.
    pub fn drain(&mut self, player: PlayerId, max: usize, now: u64) -> Vec<Message> {
        let Some(queue) = self.queues.get_mut(&player) else {
            return Vec::new();
        };
        queue.retain(|m| m.expires_at.is_none_or(|t| now < t));
        let mut out = Vec::new();
        for priority in [Priority::High, Priority::Normal, Priority::Low] {
            let mut i = 0;
            while i < queue.len() && out.len() < max {
                if queue[i].priority == priority {
                    out.extend(queue.remove(i));
                } else {
                    i += 1;
                }
            }
        }
        if queue.is_empty() {
            self.queues.remove(&player);
        }
        out
    }
    /// Call on disconnect.
    pub fn forget(&mut self, player: PlayerId) {
        self.queues.remove(&player);
        self.senders.forget(&player);
    }
}

/// Named shorthands for common audiences.
macro_rules! helpers {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) => $audience:expr;)*) => {
        impl Audience {
            $($(#[$doc])* pub fn $name($($arg: $ty),*) -> Self { $audience })*
        }
    };
}
helpers! {
    nearby(world: &WorldId, center: Vec2, radius: f32) => Self::Nearby { world: world.clone(), center, radius };
    world(world: &WorldId) => Self::World(world.clone());
    group(players: impl IntoIterator<Item = PlayerId>) => Self::Group(players.into_iter().collect());
    permission(permission: PermissionId) => Self::Permission(permission);
}
