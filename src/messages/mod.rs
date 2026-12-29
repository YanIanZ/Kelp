//! Messages: what to say, to whom, and bounded delivery queues per player.
mod outbox;
use crate::base::{AccountId, ComfortResult, PermissionId, PlayerId, Vec2, WorldId};
use crate::permissions::{Permissions, Scope};
use crate::players::Location;
use crate::text::{Language, Localization, RichText, Vars};
pub use outbox::{Delivery, Outbox};
use serde::Serialize;

/// Tells the client adapter how to present a message.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Console,
    System,
    Chat { from: PlayerId },
    Private { from: PlayerId },
    Announcement,
    WorldAnnouncement,
    Notification,
    FloatingText { at: Vec2 },
    SpeechBubble { from: PlayerId },
    Action,
    Success,
    Warning,
    Error,
    Inventory,
    Currency,
    Achievement,
}

impl MessageKind {
    /// Messages from players, which rate limits and ignore lists apply to.
    pub fn sender(&self) -> Option<PlayerId> {
        match self {
            Self::Chat { from } | Self::Private { from } | Self::SpeechBubble { from } => {
                Some(*from)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Dropped first when a queue is full.
    Low,
    #[default]
    Normal,
    High,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(RichText),
    /// Translated separately for each recipient.
    Key {
        key: String,
        count: Option<u64>,
        vars: Vars,
    },
}

/// ```
/// use kelp_server::messages::{Message, Priority};
/// let m = Message::success("Saved").priority(Priority::Low).dedupe("save");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub kind: MessageKind,
    pub content: Content,
    pub priority: Priority,
    pub expires_at: Option<u64>,
    /// A queued message with the same key is replaced.
    pub dedupe: Option<String>,
}

impl Message {
    pub fn new(kind: MessageKind, text: impl Into<RichText>) -> Self {
        Self {
            kind,
            content: Content::Text(text.into()),
            priority: Priority::Normal,
            expires_at: None,
            dedupe: None,
        }
    }
    pub fn system(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::System, text)
    }
    pub fn success(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Success, text)
    }
    pub fn warning(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Warning, text)
    }
    pub fn error(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Error, text).priority(Priority::High)
    }
    pub fn notification(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Notification, text)
    }
    pub fn chat(from: PlayerId, text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Chat { from }, text)
    }
    pub fn announcement(text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::Announcement, text).priority(Priority::High)
    }
    pub fn floating(at: Vec2, text: impl Into<RichText>) -> Self {
        Self::new(MessageKind::FloatingText { at }, text).priority(Priority::Low)
    }
    pub fn translated(kind: MessageKind, key: &str, count: Option<u64>, vars: Vars) -> Self {
        Self {
            content: Content::Key {
                key: key.into(),
                count,
                vars,
            },
            ..Self::new(kind, "")
        }
    }
    pub fn priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }
    pub fn expires_at(mut self, ms: u64) -> Self {
        self.expires_at = Some(ms);
        self
    }
    pub fn dedupe(mut self, key: &str) -> Self {
        self.dedupe = Some(key.into());
        self
    }
    /// Final text in one language.
    pub fn resolve(&self, language: &Language, locale: &Localization) -> ComfortResult<RichText> {
        match &self.content {
            Content::Text(text) => Ok(text.clone()),
            Content::Key { key, count, vars } => locale.render(language, key, *count, vars),
        }
    }
}

/// Connected player as seen by delivery.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipient {
    pub player: PlayerId,
    pub account: AccountId,
    pub language: Language,
    pub location: Option<Location>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Audience {
    All,
    Player(PlayerId),
    Group(Vec<PlayerId>),
    World(WorldId),
    Nearby {
        world: WorldId,
        center: Vec2,
        radius: f32,
    },
    /// Holders of a permission, evaluated in the recipient's world.
    Permission(PermissionId),
    Except(Box<Audience>, Vec<PlayerId>),
}

impl Audience {
    pub fn except(self, players: impl IntoIterator<Item = PlayerId>) -> Self {
        Self::Except(Box::new(self), players.into_iter().collect())
    }
    pub fn includes(&self, r: &Recipient, permissions: &Permissions, now: u64) -> bool {
        let here = r.location.as_ref();
        match self {
            Self::All => true,
            Self::Player(p) => r.player == *p,
            Self::Group(players) => players.contains(&r.player),
            Self::World(w) => here.is_some_and(|l| l.world == *w),
            Self::Nearby {
                world,
                center,
                radius,
            } => here.is_some_and(|l| l.world == *world && l.position.distance(*center) <= *radius),
            Self::Permission(p) => {
                let scope = here.map_or(Scope::Global, |l| Scope::World(l.world.clone()));
                permissions.inspect(r.account, p, &scope, now).allowed()
            }
            Self::Except(inner, players) => {
                !players.contains(&r.player) && inner.includes(r, permissions, now)
            }
        }
    }
}
