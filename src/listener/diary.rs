//! The splice discovery journal of each player: which trees they have grown by mixing two
//! seeds, and which pair made each one.
//!
//! A splice is written into the world together with the spent seed first, with its parents and
//! who mixed them on the tile. The journal is stored right after that, and a restart also reads
//! any spliced trees that are in the worlds, so a crash between the two writes loses nothing.
use super::menus::{Place, Sheet};
use super::*;
use crate::base::schema::Schema;
use crate::dialogs::Tone;
use crate::storage::{Repository, Version};
use crate::text::{RichText, TextColor, TextRules};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Most discoveries one account can hold, more than any item file has seeds to mix.
pub(super) const MAX_ENTRIES: usize = 4096;
const ROWS: usize = 8;
const BOOKS_EVERY_MS: u64 = 2_000;
/// Clients know no blocks above this number.
const LAST: u16 = 0x40c8;
/// Trades that a player can look up.
const TRADES: usize = 20;
const SEARCH: TextRules = TextRules::line(0, 30);
const DIARIES: Schema = Schema {
    kind: "kelp-diaries",
    migrations: &[],
    max_bytes: 12 * 1024 * 1024,
};

/// One recipe that a player has found by mixing two seeds on a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Discovery {
    pub seed: u32,
    pub parents: (u32, u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Diary {
    #[serde(default)]
    entries: Vec<Discovery>,
    /// Seeds that the player has put into the ground.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    planted: BTreeSet<u32>,
    /// Finished trades in words, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    trades: Vec<String>,
}

impl Diary {
    pub fn trades(&self) -> &[String] {
        &self.trades
    }
    pub fn entries(&self) -> &[Discovery] {
        &self.entries
    }
    /// Notes a mixed tree once, with its two seeds in order of their numbers.
    pub fn note(&mut self, seed: u32, (a, b): (u32, u32)) -> bool {
        let parents = (a.min(b), a.max(b));
        if self.entries.iter().any(|d| d.seed == seed) || self.entries.len() >= MAX_ENTRIES {
            return false;
        }
        self.entries.push(Discovery { seed, parents });
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Diaries(BTreeMap<AccountId, Diary>);

impl Diaries {
    pub fn of(&self, account: AccountId) -> &Diary {
        static EMPTY: Diary = Diary {
            entries: Vec::new(),
            planted: BTreeSet::new(),
            trades: Vec::new(),
        };
        self.0.get(&account).unwrap_or(&EMPTY)
    }
    fn planted(&mut self, account: AccountId, seed: u32) -> bool {
        let diary = self.0.entry(account).or_default();
        diary.planted.len() < MAX_ENTRIES && diary.planted.insert(seed)
    }
    pub fn traded(&mut self, account: AccountId, line: String) {
        let trades = &mut self.0.entry(account).or_default().trades;
        trades.insert(0, line);
        trades.truncate(TRADES);
    }
    pub fn note(&mut self, account: AccountId, seed: u32, parents: (u32, u32)) -> bool {
        self.0.entry(account).or_default().note(seed, parents)
    }
}

impl super::records::Record for Diaries {
    async fn load(repo: &Repository<'_>) -> ComfortResult<(Self, Version)> {
        let found = repo.load_document(&DIARIES, "all").await?;
        Ok(found.unwrap_or((Self::default(), Version::NEW)))
    }
    async fn save(&self, repo: &Repository<'_>, version: Version) -> ComfortResult<Version> {
        repo.save_document(&DIARIES, "all", self, version).await
    }
}

/// What the diary of the client shows: each block that the player had, or whose seed they had,
/// planted or mixed, and whether it is one of the last two. In the order of their numbers.
fn known(diary: &Diary, had: &[u32]) -> BTreeMap<u16, bool> {
    let block = |raw: u32| {
        let id = u16::try_from(raw - raw % 2).ok()?;
        // Only what grows has a page there, and the highest bit says that it was planted.
        (id <= LAST && raw > 1 && blocks::exists(u32::from(id) + 1)).then_some(id)
    };
    let mixed = diary.entries.iter().map(|d| d.seed);
    let grown = mixed.chain(diary.planted.iter().copied());
    let mut all: BTreeMap<_, _> = had
        .iter()
        .filter_map(|r| Some((block(*r)?, false)))
        .collect();
    all.extend(grown.filter_map(|seed| Some((block(seed)?, true))));
    all
}

fn block_label(seed: u32) -> Cow<'static, str> {
    seed.checked_sub(1)
        .and_then(blocks::name)
        .or_else(|| blocks::name(seed))
        .unwrap_or_else(|| format!("Seed {seed}").into())
}

pub(super) fn seed_label(seed: u32) -> Cow<'static, str> {
    blocks::name(seed).unwrap_or_else(|| format!("Seed {seed}").into())
}

fn matches_query(d: &Discovery, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let needle = query.to_ascii_lowercase();
    let has = |name: Cow<'_, str>| name.to_ascii_lowercase().contains(&needle);
    has(block_label(d.seed))
        || has(seed_label(d.seed))
        || has(seed_label(d.parents.0))
        || has(seed_label(d.parents.1))
}

fn page(diary: &Diary, farm: &farm::Farm, find: &str, page: usize) -> ComfortResult<Sheet> {
    SEARCH.check(find)?;
    let query = find.trim();
    let total = farm.recipes().count();
    let filtered: Vec<_> = diary
        .entries()
        .iter()
        .rev()
        .filter(|d| matches_query(d, query))
        .collect();
    let pages = filtered.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let summary = match total {
        0 => format!("Discovered {} splice recipes.", diary.entries().len()),
        n => format!(
            "Discovered {} of {n} splice recipes.",
            diary.entries().len()
        ),
    };
    let sub = if diary.entries().is_empty() {
        "Plant a second seed on an unripe tree to find out what they grow.".into()
    } else if filtered.is_empty() {
        format!("No discovered recipe matches \"{query}\".")
    } else if query.is_empty() {
        format!("{} entries. Page {} of {pages}.", filtered.len(), page + 1)
    } else {
        format!(
            "{} entries with \"{query}\". Page {} of {pages}.",
            filtered.len(),
            page + 1
        )
    };
    let mut s = Sheet::new("diary", "Seed Diary", cards::WRENCH)?
        .text(summary)
        .text(sub)
        .space();
    for one in filtered.into_iter().skip(page * ROWS).take(ROWS) {
        let block = block_label(one.seed);
        let (first, second) = (seed_label(one.parents.0), seed_label(one.parents.1));
        let line = RichText::new(format!("{block}: "))
            .colored(format!("{first} + {second}"), TextColor::Green);
        let icon = one.seed.checked_sub(1).and_then(|id| cards::item(id).ok());
        s = s.with(|d| match icon {
            Some(item) => d.entry(item, line),
            None => d.text(line),
        });
    }
    let to = |next| Place::Diary(query.to_owned(), next);
    Ok(s.space()
        .when(page + 1 < pages, |s| {
            s.go("next", "Next page", to(page + 1))
        })
        .when(page > 0, |s| {
            s.go("previous", "Previous page", to(page - 1))
        })
        .write("find", "Block or seed name", 1, 30)
        .submit("search", "Search", Tone::Primary, "/diary {find}")
        .when(!query.is_empty(), |s| {
            s.go("all", "All discoveries", Place::Diary(String::new(), 0))
        })
        .back_to_profile())
}

impl Connections {
    /// What the book of the client holds.
    pub(super) fn book(&self, account: AccountId) -> Vec<u8> {
        let had = self.hub.feats.kinds(account);
        crate::logon::book(known(self.hub.diaries.of(account), had).into_iter())
    }
    /// The book for a client that has another one. Clients draw all of it again with every copy,
    /// which blinks, so they never get the same one twice.
    pub(super) fn fresh_book(&mut self, slot: usize, account: AccountId) -> Option<Vec<u8>> {
        let book = self.book(account);
        let sum = Some(crate::logon::checksum(&book));
        if self.books[slot] == sum {
            return None;
        }
        self.books[slot] = sum;
        Some(crate::logon::seed_diary(&book))
    }
    /// Fills the books of everybody now and then, long before they open them.
    pub(super) fn books_step(&mut self, now: u64) {
        if now < self.hub.books_after {
            return;
        }
        self.hub.books_after = now + BOOKS_EVERY_MS;
        for slot in 0..LIMIT {
            let here = self.writers[slot].filter(|_| self.native_spawned[slot]);
            let book = here.and_then(|a| self.fresh_book(slot, a));
            if let Some(book) = book {
                self.hub.push(1 << slot, book);
            }
        }
    }
    /// The book that clients have themselves.
    pub(super) fn open_diary(&mut self, slot: usize, account: AccountId) -> Arc<[u8]> {
        let open = crate::logon::window("show_seed_diary_ui");
        match self.fresh_book(slot, account) {
            Some(book) => crate::logon::ordered_packets(&[&book, &open]).into(),
            None => open.into(),
        }
    }
    /// What clients ask for, or none if the packet is about something else.
    pub(super) fn answer_diary(
        &mut self,
        slot: usize,
        account: AccountId,
        text: &str,
    ) -> Option<Arc<[u8]>> {
        if dialogs::field(text, "action") != Some("get_seed_diary_data") {
            return None;
        }
        self.books[slot] = None;
        self.fresh_book(slot, account).map(Into::into)
    }
    /// A seed is in the ground, and that is stored.
    pub(super) fn planted(&mut self, account: AccountId, seed: u32) {
        if self.hub.diaries.planted(account, seed) {
            self.hub.diaries_due = Some(Instant::now());
        }
    }
    pub(super) fn diary_page(
        &self,
        account: AccountId,
        find: &str,
        at: usize,
    ) -> ComfortResult<Sheet> {
        if !self.ledger.sells_blocks() {
            return Err(ComfortError::not_found("this is switched off"));
        }
        page(self.hub.diaries.of(account), &self.farm, find, at)
    }

    /// Answers a stored splice, and notes it once if it is new to the player.
    pub(super) fn spliced(&mut self, account: AccountId, seed: u32, parents: (u32, u32)) {
        let (there, added) = (seed_label(parents.0), seed_label(parents.1));
        let text = format!(
            "`w{there}`` and `w{added}`` grow into a `2{} Tree`` now!",
            block_label(seed)
        );
        self.bubble(account, &text);
        self.sound(account, sounds::Cue::Splice);
        self.count(account, achievements::Track::Spliced);
        if !self.hub.diaries.note(account, seed, parents) {
            return;
        }
        self.hub.diaries_due = Some(Instant::now());
        let (a, b) = (parents.0.min(parents.1), parents.0.max(parents.1));
        let block = block_label(seed);
        let (first, second) = (seed_label(a), seed_label(b));
        let text = format!(
            "`2New splice discovered:`` {block} ({first} + {second}). Type `w/diary`` to see your journal."
        );
        self.tell(account, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn drawn(sheet: ComfortResult<Sheet>) -> String {
        let (dialog, _) = sheet.unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }

    fn farm() -> farm::Farm {
        let kind = |seconds, rarity, parents| farm::Kind {
            seconds,
            rarity,
            parents,
            returns: false,
            seedless: false,
            farmable: false,
        };
        farm::Farm::new(
            [
                (3, kind(4, 1, None)),
                (11, kind(4, 1, None)),
                (15, kind(8, 2, Some((11, 3)))),
                (17, kind(8, 2, Some((3, 3)))),
                // Missing parents cannot be mixed and do not count toward the total.
                (187, kind(8, 5, Some((183, 61)))),
            ]
            .into(),
        )
    }

    #[test]
    fn splices_are_noted_once_in_any_order_and_bounded() {
        let f = farm();
        assert_eq!(f.recipes().count(), 2);
        let mut d = Diary::default();
        assert!(drawn(page(&d, &f, "", 0)).contains("Discovered 0 of 2 splice recipes."));
        assert!(d.note(15, (11, 3)));
        assert!(!d.note(15, (3, 11)), "reversed order is the same discovery");
        assert!(d.note(17, (3, 3)));
        assert_eq!(
            d.entries(),
            [
                Discovery {
                    seed: 15,
                    parents: (3, 11)
                },
                Discovery {
                    seed: 17,
                    parents: (3, 3)
                },
            ]
        );
        // Two-word searches find both the grown block and its parent seeds.
        let cave = drawn(page(&d, &f, "Cave Background", 0));
        assert!(
            cave.contains("Cave Background")
                && cave.contains("Dirt Seed + Rock Seed")
                && !cave.contains("Grass:"),
            "{cave}"
        );
        let rock = drawn(page(&d, &f, "rock seed", 0));
        assert!(rock.contains("Cave Background") && !rock.contains("Grass:"));
        assert!(drawn(page(&d, &f, "Poppy", 0)).contains("No discovered recipe matches"));
        let escaped = drawn(page(&d, &f, "add_button|x|y", 0));
        assert!(!escaped.contains("\nadd_button|x"), "{escaped}");
        assert!(page(&d, &f, "bad\nline", 0).is_err());
        assert!(page(&d, &f, "bad\0char", 0).is_err());
        assert!(page(&d, &f, &"x".repeat(31), 0).is_err());

        let mut full = Diary::default();
        for n in 0..MAX_ENTRIES as u32 {
            assert!(full.note(1000 + 2 * n + 1, (3, 11)));
        }
        assert!(!full.note(999_999, (3, 11)));
        assert_eq!(full.entries().len(), MAX_ENTRIES);
        let paged = drawn(page(&full, &f, "", 2));
        assert!(
            paged.contains("Page 3 of 512.")
                && paged.contains("|next|")
                && paged.contains("|previous|")
        );

        let empty: Diary = serde_json::from_str("{}").unwrap();
        assert!(empty.entries().is_empty());
    }

    #[tokio::test]
    async fn invalid_denied_or_repeated_splices_keep_stock_and_log_once() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = ledger::Ledger::unreliable(ledger::Options {
            blocks: true,
            ..Default::default()
        })
        .await?;
        slots.farm = farm();
        let (_, [alpha, bravo]) = Store::with(&slots.ledger, ["Alpha", "Bravo"]).await?;
        slots
            .ledger
            .purchase(
                alpha,
                ledger::Order {
                    key: "alpha",
                    page: 1,
                    goods: vec![(3, 4), (11, 4)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        slots
            .ledger
            .purchase(
                bravo,
                ledger::Order {
                    key: "bravo",
                    page: 1,
                    goods: vec![(3, 2), (11, 2)],
                    cost: 1,
                    day: None,
                },
            )
            .await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let world = WorldId::parse("GARDEN1")?;
        slots
            .ledger
            .enter(engine.state_mut(), &world, Some(alpha))
            .await?;
        let (sx, sy) = terrain::safe_position(engine.state(), &world, None)?.unwrap();
        let pa = terrain::enter(engine.state_mut(), 1, &world, (sx, sy))?;
        player::equip(engine.state_mut(), pa)?;
        let point = Checkpoint::capture(engine.state(), pa).unwrap();
        let pb = terrain::enter(engine.state_mut(), 2, &world, (sx, sy))?;
        player::equip(engine.state_mut(), pb)?;
        let (x, y) = (point.x + 1, point.floor - 1);
        for (pid, count) in [(pa, 4u16), (pb, 2u16)] {
            let items = engine.state().items.clone();
            let inv = &mut engine.state_mut().players.get_mut(&pid).unwrap().inventory;
            for raw in [3u64, 11] {
                inv.try_add(&items, ItemId::new(raw).unwrap(), count)?;
            }
        }
        let seeds_of = async |slots: &Connections, who: AccountId| -> Result<Vec<(u16, u16)>> {
            let bag = slots.ledger.bag(who).await?.0;
            Ok(bag
                .into_iter()
                .filter(|(id, _)| !matches!(id, 18 | 32))
                .collect())
        };
        let act = |tool: u32, tx: u32, ty: u32| {
            let mut h = [0u8; 56];
            h[0] = 3;
            for (at, v) in [(20, tool), (44, tx), (48, ty)] {
                h[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            h
        };
        let style = dialogs::Style::default();
        let step = async |slots: &mut Connections,
                          engine: &mut ComfortEngine,
                          who: AccountId,
                          pid: PlayerId,
                          tool: u32,
                          clock: u64| {
            let hand = tools::Hand {
                style: &style,
                cracks: &mut slots.cracks,
                farm: &mut slots.farm,
                name: "Player",
                clock,
                now: clock,
                meals: Default::default(),
                lucky: false,
                able: abilities::of(&Default::default()),
            };
            tools::use_tool(
                &slots.ledger,
                &mut slots.unconfirmed,
                engine.state_mut(),
                who,
                pid,
                &act(tool, x, y),
                hand,
            )
            .await
        };

        // Alpha plants Rock Seed (11) at (x, y).
        step(&mut slots, &mut engine, alpha, pa, 11, 1_000).await?;
        slots.ledger.store_edits().await;
        slots.confirm_edits(engine.state_mut()).await;
        assert!(slots.hub.diaries.of(alpha).entries().is_empty());

        // Bravo has no build rights: refused, Bravo's stock stays untouched, diary stays empty.
        assert!(step(&mut slots, &mut engine, bravo, pb, 3, 1_500)
            .await
            .is_err());
        assert_eq!(seeds_of(&slots, bravo).await?, [(3, 2), (11, 2)]);
        assert!(slots.hub.diaries.of(bravo).entries().is_empty());

        // Invalid combination (11 + 11): refused without spending Alpha's Rock Seed.
        step(&mut slots, &mut engine, alpha, pa, 11, 1_500).await?;
        assert!(slots.unconfirmed.is_empty());
        assert_eq!(seeds_of(&slots, alpha).await?, [(3, 4), (11, 3)]);
        assert!(slots.hub.diaries.of(alpha).entries().is_empty());

        // Valid splice (11 + 3 -> 15 Cave Background Seed): not in the diary before confirm.
        step(&mut slots, &mut engine, alpha, pa, 3, 2_000).await?;
        assert!(
            slots.hub.diaries.of(alpha).entries().is_empty(),
            "not stored yet"
        );
        slots.ledger.store_edits().await;
        slots.confirm_edits(engine.state_mut()).await;
        assert_eq!(
            slots.hub.diaries.of(alpha).entries(),
            [Discovery {
                seed: 15,
                parents: (3, 11)
            }]
        );
        assert_eq!(seeds_of(&slots, alpha).await?, [(3, 3), (11, 3)]);
        // The first splice is an achievement as well.
        slots.ledger.store_edits().await;
        slots.confirm_edits(engine.state_mut()).await;

        // Third seed on an already spliced tree is refused without spending.
        step(&mut slots, &mut engine, alpha, pa, 3, 2_500).await?;
        assert!(slots.unconfirmed.is_empty());
        assert_eq!(seeds_of(&slots, alpha).await?, [(3, 3), (11, 3)]);

        // Harvest when ripe, then splice the same pair in reverse order (3 + 11 -> 15): no duplicate.
        step(&mut slots, &mut engine, alpha, pa, 18, 20_000).await?;
        step(&mut slots, &mut engine, alpha, pa, 3, 21_000).await?;
        step(&mut slots, &mut engine, alpha, pa, 11, 22_000).await?;
        slots.ledger.store_edits().await;
        slots.confirm_edits(engine.state_mut()).await;
        assert_eq!(slots.hub.diaries.of(alpha).entries().len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn a_crash_between_the_world_and_the_diary_still_keeps_the_discovery() -> Result<()> {
        let dir = ledger::tests::Dir::new();
        let options = ledger::Options {
            blocks: true,
            ..Default::default()
        };
        let alpha = AccountId::new(1).unwrap();
        let world = WorldId::parse("SPLICE1")?;
        let place = (0, 0);
        {
            let ledger = dir.open_with(options).await;
            ledger
                .purchase(
                    alpha,
                    ledger::Order {
                        key: "seeds",
                        page: 1,
                        goods: vec![(3, 1), (11, 1)],
                        cost: 1,
                        day: None,
                    },
                )
                .await?;
            let mut engine = ComfortEngine::new(ComfortConfig::default())?;
            ledger
                .enter(engine.state_mut(), &world, Some(alpha))
                .await?;
            let extra = ledger::Extra {
                leaves: Some(vec![]),
                spends: Some(11),
                plant: Some(ledger::Plant {
                    at: 1_000,
                    fruit: 2,
                    spliced: true,
                    splice: Some((3, 11, alpha)),
                }),
                words: None,
            };
            let tree = TileCell {
                fg_raw: 15,
                ..TileCell::AIR
            };
            let after = vec![(3, 1), (18, 1), (32, 1)];
            ledger
                .change_later(alpha, &world, place, tree, &after, extra)
                .await?;
            // Commit the world edit to disk, then drop everything before the diary document is written.
            ledger.store_edits().await;
        }
        {
            let mut slots = super::super::tests::connections().await?;
            slots.ledger = dir.open_with(options).await;
            slots.farm = farm();
            slots.hub.load(&slots.ledger).await?;
            assert_eq!(
                slots.hub.diaries.of(alpha).entries(),
                [Discovery {
                    seed: 15,
                    parents: (3, 11)
                }],
                "recovered from the spliced tile after crash"
            );
            // Save the diary, clear the tile, and shut down cleanly.
            slots.save_records(true).await;
            let clear = ledger::Extra {
                leaves: Some(vec![]),
                ..Default::default()
            };
            let after = vec![(3, 1), (18, 1), (32, 1)];
            slots
                .ledger
                .change_later(alpha, &world, place, TileCell::AIR, &after, clear)
                .await?;
            slots.ledger.shut().await?;
        }
        {
            let ledger = dir.open_with(options).await;
            let mut hub = hub::Hub::new(hub::Features::default())?;
            hub.load(&ledger).await?;
            assert_eq!(
                hub.diaries.of(alpha).entries(),
                [Discovery {
                    seed: 15,
                    parents: (3, 11)
                }],
                "kept in the diary record after the tree is gone"
            );
            ledger.shut().await?;
        }
        Ok(())
    }

    #[test]
    fn the_book_of_the_client_knows_what_was_had_and_what_was_grown() {
        let mut all = Diaries::default();
        let who = AccountId::new(1).unwrap();
        assert!(all.planted(who, 3) && !all.planted(who, 3));
        assert!(all.note(who, 17, (3, 3)));
        // Dirt and its seed are one page. Air, a fist and what does not grow have none.
        let book = known(all.of(who), &[2, 3, 10, 0, 1, 18, 32]);
        assert_eq!(
            book.into_iter().collect::<Vec<_>>(),
            [(2, true), (10, false), (16, true)]
        );
        let packet =
            crate::logon::seed_diary(&crate::logon::book([(2, true), (10, false)].into_iter()));
        assert!(packet.ends_with(&[1, 2, 4, 0, 0, 0, 2, 0x80, 10, 0]));
        let old: Diary = serde_json::from_str("{\"entries\":[]}").unwrap();
        assert_eq!(old, Diary::default());
    }
}
