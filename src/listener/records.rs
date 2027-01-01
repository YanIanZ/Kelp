//! Reports, sanctions and friendships. Each kind is one record that is replaced as a
//! whole, and written while the simulation goes on. A change counts once it is stored.
//! Until then it is a draft, and later changes are made on top of it.
use super::ledger::{outcome, Ledger, Task};
use crate::base::{AccountId, ComfortError, ComfortResult};
use crate::events::Calendar;
use crate::gameplay::{Collections, Progress, QuestLogs};
use crate::inventory::{Kennels, Looks};
use crate::social::{Groups, GuildLeague, Moderation, Relations};
use crate::storage::{Repository, Version};
use std::time::{Duration, Instant};

/// Changes that may wait for one record.
const MAX_WAITING: usize = 64;
const RETRY: Duration = Duration::from_secs(1);

pub(super) trait Record: Clone + Default + serde::Serialize + Send + 'static {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)>;
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version>;
}
impl Record for Moderation {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_moderation().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_moderation(self, version).await
    }
}
impl Record for Looks {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_looks().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_looks(self, version).await
    }
}
impl Record for Kennels {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_kennels().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_kennels(self, version).await
    }
}
impl Record for Progress {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_progress().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_progress(self, version).await
    }
}
impl Record for QuestLogs {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_quests().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_quests(self, version).await
    }
}
impl Record for Collections {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_collections().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_collections(self, version).await
    }
}
impl Record for Calendar {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_calendar().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_calendar(self, version).await
    }
}
impl Record for Relations {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_relations().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_relations(self, version).await
    }
}
impl Record for Groups {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_groups().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_groups(self, version).await
    }
}
impl Record for GuildLeague {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        repo.load_guild_league().await
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_guild_league(self, version).await
    }
}

/// What happens once a change is stored, or known not to be.
#[derive(Default)]
pub(super) struct Follow {
    /// Whoever made the change and gets the answer. Nobody for upkeep.
    pub account: Option<AccountId>,
    pub answer: String,
    /// Another player to be told.
    pub notice: Option<(AccountId, String)>,
    /// Additional players to be told (for example guild members).
    pub notices: Vec<(AccountId, String)>,
    /// An account that may have been banned.
    pub ban: Option<AccountId>,
    /// Time of the change.
    pub now: u64,
}

struct Draft<T> {
    value: T,
    then: Vec<Follow>,
}

/// What the store holds after an attempt.
pub(super) struct Stored<T> {
    value: T,
    version: Version,
    /// Whether that is what was to be stored.
    pub(super) kept: bool,
}

/// Runs beside the simulation. After an error it finds out what is stored, because
/// the write may have happened. Without a value it only reads.
pub(super) async fn attempt<T: Record>(
    repo: &Repository<'_>,
    value: Option<T>,
    version: Version,
) -> ComfortResult<Stored<T>> {
    if let Some(value) = &value {
        if let Ok(version) = value.save(repo, version).await {
            let (value, kept) = (value.clone(), true);
            return Ok(Stored {
                value,
                version,
                kept,
            });
        }
    }
    let (found, version) = T::load(repo).await?;
    let bytes = |v: &T| {
        serde_json::to_vec(v).map_err(|_| ComfortError::internal("record cannot be compared"))
    };
    Ok(match value {
        // Keeps what is not stored, such as counters of rate limits.
        Some(value) if bytes(&value)? == bytes(&found)? => Stored {
            value,
            version,
            kept: true,
        },
        _ => Stored {
            value: found,
            version,
            kept: false,
        },
    })
}

/// A write and the draft it stores. Without a draft the store is only read again.
struct Saving<T> {
    draft: Option<Draft<T>>,
    task: Task<Stored<T>>,
}

pub(super) struct Document<T> {
    live: T,
    version: Version,
    saving: Option<Saving<T>>,
    waiting: Option<Draft<T>>,
    /// The store could not be read after an error. Set to when to try again.
    unknown: Option<Instant>,
}

impl<T: Record> Default for Document<T> {
    fn default() -> Self {
        Self::new(T::default(), Version::NEW)
    }
}
impl<T> std::ops::Deref for Document<T> {
    type Target = T;
    /// What is stored, which is all that counts.
    fn deref(&self) -> &T {
        &self.live
    }
}

impl<T: Record> Document<T> {
    pub fn new(live: T, version: Version) -> Self {
        Self {
            live,
            version,
            saving: None,
            waiting: None,
            unknown: None,
        }
    }
    pub fn idle(&self) -> bool {
        self.saving.is_none() && self.waiting.is_none()
    }
    /// Including changes that are not stored yet. Base further changes on this.
    pub fn newest(&self) -> &T {
        let saving = self.saving.as_ref().and_then(|s| s.draft.as_ref());
        self.waiting
            .as_ref()
            .or(saving)
            .map_or(&self.live, |d| &d.value)
    }
    /// Replaces the record with a changed copy of [`Self::newest`].
    pub fn change(&mut self, value: T, then: Follow) -> ComfortResult<()> {
        if self.unknown.is_some() {
            return Err(ComfortError::storage("record cannot be read"));
        }
        let draft = self.waiting.get_or_insert_with(|| Draft {
            value: value.clone(),
            then: Vec::new(),
        });
        if draft.then.len() >= MAX_WAITING {
            return Err(ComfortError::limit_exceeded("too busy, try again"));
        }
        draft.value = value;
        draft.then.push(then);
        Ok(())
    }

    /// Notes a finished write and begins the next one. Returns what follows, and
    /// whether the change was stored. Only waits for the disk if told to.
    pub async fn step(&mut self, ledger: &Ledger, wait: bool) -> Vec<(Follow, bool)> {
        let mut done = Vec::new();
        let mut follow = |draft: Option<Draft<T>>, kept: bool| {
            let then = draft.into_iter().flat_map(|d| d.then);
            done.extend(then.map(|f| (f, kept)));
        };
        if let Some(Saving { task, .. }) = &mut self.saving {
            if wait || task.is_finished() {
                let result = outcome(task).await;
                let draft = self.saving.take().and_then(|s| s.draft);
                let kept = matches!(&result, Ok(stored) if stored.kept);
                follow(draft, kept);
                if !kept {
                    // Made on top of a change that does not exist.
                    follow(self.waiting.take(), false);
                }
                self.unknown = match result {
                    Ok(stored) => {
                        (self.live, self.version) = (stored.value, stored.version);
                        None
                    }
                    Err(_) => Some(Instant::now() + RETRY),
                };
            }
        }
        if self.saving.is_none() {
            let draft = self.waiting.take();
            if draft.is_some() || self.unknown.is_some_and(|at| at <= Instant::now()) {
                let value = draft.as_ref().map(|d| d.value.clone());
                let task = ledger.write(value, self.version);
                self.saving = Some(Saving { draft, task });
            }
        }
        done
    }
}
