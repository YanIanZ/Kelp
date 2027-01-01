//! Achievements: what a player has done since the account was made, in steps that get longer,
//! and the collection of all kinds of things the player ever had. Counts only grow, and the
//! reward of each step has a key of its own, so it is paid once whatever is counted again.
use super::ledger::rewards::Reward;
use super::menus::{Place, Sheet};
use super::missions::Deed;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::schema::Schema;
use crate::dialogs::Tone;
use crate::storage::{Repository, Version};
use crate::text::{RichText, TextColor};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What is counted. The names are part of what is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Track {
    Broken,
    Placed,
    Harvested,
    Spliced,
    Caught,
    Sold,
    /// Different things in the collection.
    Kinds,
}
impl Track {
    const ALL: [Self; 7] = [
        Self::Broken,
        Self::Placed,
        Self::Harvested,
        Self::Spliced,
        Self::Caught,
        Self::Sold,
        Self::Kinds,
    ];
    fn about(self) -> &'static str {
        match self {
            Self::Broken => "Break blocks",
            Self::Placed => "Place blocks",
            Self::Harvested => "Harvest ripe trees",
            Self::Spliced => "Mix two seeds",
            Self::Caught => "Catch fish",
            Self::Sold => "Sell from your vending machines",
            Self::Kinds => "Have different things",
        }
    }
}

struct Feat {
    /// Part of the key of the reward. Never change it.
    id: &'static str,
    name: &'static str,
    track: Track,
    needs: u32,
    gems: u64,
}
const fn f(id: &'static str, name: &'static str, track: Track, needs: u32, gems: u64) -> Feat {
    Feat {
        id,
        name,
        track,
        needs,
        gems,
    }
}
/// Steps of a track follow each other, the shortest first.
const ALL: [Feat; 19] = [
    f("broken-1", "Rubble Maker", Track::Broken, 50, 5),
    f("broken-2", "Quarry Hand", Track::Broken, 1_000, 25),
    f("broken-3", "Mountain Mover", Track::Broken, 10_000, 100),
    f("placed-1", "Bricklayer", Track::Placed, 50, 5),
    f("placed-2", "Town Planner", Track::Placed, 1_000, 25),
    f("placed-3", "City Founder", Track::Placed, 10_000, 100),
    f("harvested-1", "Green Fingers", Track::Harvested, 10, 5),
    f("harvested-2", "Orchard Keeper", Track::Harvested, 250, 25),
    f(
        "harvested-3",
        "Harvest Legend",
        Track::Harvested,
        2_500,
        100,
    ),
    f("spliced-1", "First Graft", Track::Spliced, 1, 5),
    f("spliced-2", "Seed Scholar", Track::Spliced, 50, 25),
    f("caught-1", "First Bite", Track::Caught, 1, 5),
    f("caught-2", "Old Salt", Track::Caught, 100, 25),
    f("sold-1", "Open for Business", Track::Sold, 10, 5),
    f("sold-2", "Market Name", Track::Sold, 250, 25),
    f("kinds-1", "Full Pockets", Track::Kinds, 10, 5),
    f("kinds-2", "Collector", Track::Kinds, 50, 25),
    f("kinds-3", "Curator", Track::Kinds, 200, 100),
    f("kinds-4", "Living Museum", Track::Kinds, 500, 250),
];
/// The achievement of a name, for the titles it gives.
#[cfg(test)]
pub(super) fn feat(id: &str) -> Option<&'static str> {
    ALL.iter().find(|f| f.id == id).map(|f| f.name)
}
/// What it takes for the achievement of a name, for a page that says why.
pub(super) fn requirement(id: &str) -> Option<String> {
    ALL.iter()
        .find(|f| f.id == id)
        .map(|f| format!("{}: {}", f.track.about().to_lowercase(), f.needs))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(default)]
    counts: BTreeMap<Track, u32>,
    /// Every kind of thing the player ever had, the newest last.
    #[serde(default)]
    kinds: Vec<u32>,
    #[serde(default)]
    earned: BTreeSet<String>,
}
impl Record {
    fn count(&self, track: Track) -> u32 {
        match track {
            Track::Kinds => self.kinds.len() as u32,
            _ => self.counts.get(&track).copied().unwrap_or(0),
        }
    }
    /// Steps that are done and not rewarded yet.
    fn done(&self) -> impl Iterator<Item = usize> + '_ {
        let all = ALL.iter().enumerate();
        all.filter(|(_, f)| self.count(f.track) >= f.needs && !self.earned.contains(f.id))
            .map(|(n, _)| n)
    }
}

/// What all players have done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Feats {
    players: BTreeMap<AccountId, Record>,
    /// Who got a step further since the rewards were paid last.
    #[serde(skip)]
    waiting: BTreeSet<AccountId>,
}

const FEATS: Schema = Schema {
    kind: "kelp-achievements",
    migrations: &[],
    max_bytes: 12 * 1024 * 1024,
};
impl super::records::Record for Feats {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        let found = repo.load_document(&FEATS, "all").await?;
        Ok(found.unwrap_or((Self::default(), Version::NEW)))
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_document(&FEATS, "all", self, version).await
    }
}

impl Feats {
    pub fn wait(&self) -> bool {
        !self.waiting.is_empty()
    }
    /// All kinds of things a player ever had.
    pub fn kinds(&self, account: AccountId) -> &[u32] {
        &self.of(account).kinds
    }
    #[cfg(test)]
    pub(super) fn grant(&mut self, account: AccountId, id: &str) {
        self.players
            .entry(account)
            .or_default()
            .earned
            .insert(id.into());
    }
    /// Whether the account has earned the achievement of this id.
    pub fn has(&self, account: AccountId, id: &str) -> bool {
        self.of(account).earned.contains(id)
    }
    fn of(&self, account: AccountId) -> &Record {
        static NONE: Record = Record {
            counts: BTreeMap::new(),
            kinds: Vec::new(),
            earned: BTreeSet::new(),
        };
        self.players.get(&account).unwrap_or(&NONE)
    }
    fn count(&mut self, account: AccountId, track: Track) {
        let record = self.players.entry(account).or_default();
        let n = record.counts.entry(track).or_default();
        *n = n.saturating_add(1);
        if record.done().next().is_some() {
            self.waiting.insert(account);
        }
    }
    /// Whether any of it is new.
    fn have(&mut self, account: AccountId, things: impl Iterator<Item = u32>) -> bool {
        let record = self.players.entry(account).or_default();
        let before = record.kinds.len();
        // A fist and a wrench are part of every player.
        for raw in things.filter(|raw| !matches!(raw, 18 | 32)) {
            if !record.kinds.contains(&raw) {
                record.kinds.push(raw);
            }
        }
        if record.done().next().is_some() {
            self.waiting.insert(account);
        }
        self.players[&account].kinds.len() > before
    }
}

fn line(record: &Record, track: Track) -> (String, TextColor) {
    let count = record.count(track);
    let mut steps = ALL.iter().filter(|f| f.track == track);
    match steps.clone().find(|f| f.needs > count) {
        Some(f) => {
            let text = format!("{}: {count} of {} ({} gems)", f.name, f.needs, f.gems);
            (text, TextColor::White)
        }
        None => {
            let last = steps.next_back().map_or("", |f| f.name);
            (format!("{last}: all done, {count}"), TextColor::Green)
        }
    }
}

fn page(record: &Record) -> ComfortResult<Sheet> {
    let s = Sheet::new("achievements", "Achievements", cards::WRENCH)?.text(format!(
        "You have {} of {}. Rewards come by themselves.",
        record.earned.len(),
        ALL.len()
    ));
    let s = Track::ALL.iter().fold(s, |s, track| {
        let (text, color) = line(record, *track);
        s.space()
            .text(RichText::default().colored(text, color))
            .text(track.about())
    });
    let names = ALL.iter().filter(|f| record.earned.contains(f.id));
    let names: Vec<_> = names.map(|f| f.name).collect();
    Ok(s.space()
        .when(!names.is_empty(), |s| {
            s.text(format!("Earned: {}.", names.join(", "))).space()
        })
        .go("collection", "Your collection", Place::Collection(0))
        .types("back", "Back", Tone::Plain, "/profile"))
}

fn shelf(record: &Record, at: usize) -> ComfortResult<Sheet> {
    let newest: Vec<u32> = record.kinds.iter().rev().copied().collect();
    let s = Sheet::new("collection", "Your collection", cards::WRENCH)?.text(format!(
        "{} different things so far, the newest first. What you give away stays here.",
        newest.len()
    ));
    let s = s.rows(&newest, at, Place::Collection, |raw| {
        let name = blocks::name(*raw).unwrap_or_else(|| format!("Item {raw}").into());
        (name.into_owned(), None)
    });
    Ok(s.space().go("achievements", "Back", Place::Achievements))
}

impl Connections {
    pub(super) fn achievements_page(&self, account: AccountId) -> ComfortResult<Sheet> {
        page(self.hub.feats.of(account))
    }
    pub(super) fn collection_page(&self, account: AccountId, at: usize) -> ComfortResult<Sheet> {
        shelf(self.hub.feats.of(account), at)
    }

    /// Counts something that is stored.
    pub(super) fn count(&mut self, account: AccountId, track: Track) {
        self.hub.feats.count(account, track);
        self.keep_feats();
    }
    pub(super) fn count_deed(&mut self, account: AccountId, deed: Deed) {
        let track = match deed {
            Deed::Broke(_) => Track::Broken,
            Deed::Placed(_) => Track::Placed,
            Deed::Harvested(_) => Track::Harvested,
            Deed::Caught(_) => Track::Caught,
            Deed::Sold(..) => Track::Sold,
            Deed::Planted(_) | Deed::Bought(..) => return,
        };
        self.count(account, track);
    }
    /// Everything in a bag belongs to the collection, however it got there.
    pub(super) fn possesses(&mut self, account: AccountId, things: impl Iterator<Item = u32>) {
        if self.hub.feats.have(account, things) {
            self.keep_feats();
        }
    }
    fn keep_feats(&mut self) {
        let due = Instant::now() + Duration::from_secs(5);
        let old = self.hub.feats_due.get_or_insert(due);
        *old = due.min(*old);
    }

    pub(super) async fn pay_achievements(&mut self) {
        for account in std::mem::take(&mut self.hub.feats.waiting) {
            let done: Vec<_> = self.hub.feats.of(account).done().collect();
            for n in done {
                if !self.hub.earning.insert((account, n)) {
                    continue;
                }
                let key = format!("achievement:{}:{}", account.get(), ALL[n].id);
                match self.ledger.reward_later(account, &key, ALL[n].gems).await {
                    Ok(Reward::Paid(ticket, purse)) => {
                        let changes = [Change::Achievement(n), Change::Purse(purse)];
                        self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                            ticket,
                            account,
                            change,
                        }));
                    }
                    // Paid before the server stopped. Only the note was lost.
                    Ok(Reward::Known) => self.rewarded_feat(account, n, true),
                    // The next thing that is counted tries it again.
                    Err(_) => {
                        self.hub.earning.remove(&(account, n));
                    }
                }
            }
        }
    }
    /// The reward is stored, or the store lost it.
    pub(super) fn rewarded_feat(&mut self, account: AccountId, n: usize, kept: bool) {
        self.hub.earning.remove(&(account, n));
        if !kept {
            return;
        }
        let Feat { id, name, gems, .. } = ALL[n];
        let record = self.hub.feats.players.entry(account).or_default();
        record.earned.insert(id.into());
        self.keep_feats();
        let text = format!("`2Achievement:`` {name}. You got {gems} gems.");
        self.tell(account, &text);
        if let Some(i) = self.slot_of(account) {
            self.hub.push(1 << i, crate::logon::overlay(&text));
        }
        self.sound(account, sounds::Cue::Reward);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::Dir;
    use super::*;

    #[test]
    fn steps_get_longer_and_every_id_is_used_once() {
        let ids: BTreeSet<_> = ALL.iter().map(|f| f.id).collect();
        let names: BTreeSet<_> = ALL.iter().map(|f| f.name).collect();
        assert_eq!((ids.len(), names.len()), (ALL.len(), ALL.len()));
        for track in Track::ALL {
            let steps: Vec<_> = ALL.iter().filter(|f| f.track == track).collect();
            assert!(!steps.is_empty());
            let grows = |w: &[&Feat]| w[0].needs < w[1].needs && w[0].gems < w[1].gems;
            assert!(steps.windows(2).all(grows));
        }
    }

    #[test]
    fn a_collection_knows_every_kind_once_and_keeps_what_was_given_away() {
        let who = AccountId::new(1).unwrap();
        let mut feats = Feats::default();
        assert!(feats.have(who, [18, 32, 2, 3].into_iter()));
        assert!(!feats.have(who, [3, 2].into_iter()), "nothing new");
        assert!(feats.have(who, [10].into_iter()));
        assert_eq!(feats.of(who).kinds, [2, 3, 10]);
        assert!(!feats.wait());
        feats.have(who, 20..30);
        assert!(feats.wait());
        // Stored by name, so that the order in the code does not matter.
        feats.count(who, Track::Broken);
        let json = serde_json::to_string(&feats).unwrap();
        assert!(json.contains(r#""broken":1"#), "{json}");
        let back: Feats = serde_json::from_str(&json).unwrap();
        assert_eq!(back.of(who), feats.of(who));
        // All items of the game fit for a thousand collectors.
        let all: Vec<u32> = (0..2_000).collect();
        assert!(serde_json::to_string(&all).unwrap().len() < 12_000);
    }

    async fn settle(slots: &mut Connections, engine: &mut ComfortEngine) {
        for _ in 0..3 {
            slots.confirm_edits(engine.state_mut()).await;
            slots.ledger.store_edits().await;
        }
        slots.confirm_edits(engine.state_mut()).await;
    }

    #[tokio::test]
    async fn every_step_is_paid_once_also_if_its_note_is_lost() -> Result<()> {
        let dir = Dir::new();
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let world = WorldId::parse("FIELD")?;
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = dir.open().await;
        slots.hub.load(&slots.ledger).await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let gems = slots.ledger.bag(id).await?.1;
        for n in 0..49 {
            slots.did(id, &world, Deed::Broke(2), n);
        }
        settle(&mut slots, &mut engine).await;
        assert_eq!(slots.ledger.bag(id).await?.1, gems);
        slots.did(id, &world, Deed::Broke(2), 50);
        slots.did(id, &world, Deed::Broke(2), 51);
        settle(&mut slots, &mut engine).await;
        assert_eq!(slots.ledger.bag(id).await?.1, gems + 5);
        assert!(slots.hub.feats.of(id).earned.contains("broken-1"));
        // The server dies before the counts and the note are stored, and the player does it
        // all again.
        slots.ledger.store_edits().await;
        drop(slots);
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = dir.open().await;
        slots.hub.load(&slots.ledger).await?;
        assert_eq!(slots.hub.feats.of(id).count(Track::Broken), 0);
        for n in 0..50 {
            slots.did(id, &world, Deed::Broke(2), n);
        }
        settle(&mut slots, &mut engine).await;
        assert!(slots.hub.feats.of(id).earned.contains("broken-1"));
        assert_eq!(slots.ledger.bag(id).await?.1, gems + 5, "paid twice");
        slots.save_records(true).await;
        slots.ledger.shut().await?;
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = dir.open().await;
        slots.hub.load(&slots.ledger).await?;
        assert_eq!(slots.hub.feats.of(id).count(Track::Broken), 50);
        Ok(())
    }
}
