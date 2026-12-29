//! Native Kelp Supply. Prices and grants are resolved from the current page.
use super::*;
use crate::logon;
use std::fmt::Write;

#[derive(Clone, Copy)]
struct Offer {
    key: &'static str,
    label: &'static str,
    dirt: u8,
    rock: u8,
    cost: u8,
}

const fn pack(key: &'static str, label: &'static str, dirt: u8, rock: u8, cost: u8) -> Offer {
    Offer {
        key,
        label,
        dirt,
        rock,
        cost,
    }
}

const BASIC: [Offer; 2] = [
    pack("dirt", "Dirt", 10, 0, 10),
    pack("rock", "Rock", 0, 5, 15),
];
const BULK: [Offer; 2] = [
    pack("soil", "Garden plot", 30, 0, 25),
    pack("stone", "Quarry", 0, 12, 30),
];
const BUNDLES: [Offer; 3] = [
    pack("camp", "Campsite", 10, 3, 16),
    pack("cabin", "Cliff cabin", 20, 8, 35),
    pack("harbor", "Harbor works", 45, 15, 65),
];
const DAILY: [Offer; 3] = [
    pack("tide", "Low tide", 12, 2, 9),
    pack("reef", "Reef shelf", 6, 4, 9),
    pack("dune", "Sandbar", 18, 1, 10),
];

#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub(super) struct History {
    pub(super) last_daily: u32,
    // Most recent first. Each record contains quantities, cost and resulting balance.
    pub(super) rows: [[u8; 4]; 5],
}

impl History {
    pub fn encode(self) -> [u8; 24] {
        let mut out = [0; 24];
        out[..4].copy_from_slice(&self.last_daily.to_le_bytes());
        out[4..].copy_from_slice(self.rows.as_flattened());
        out
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let data: &[u8; 24] = bytes.try_into()?;
        let mut h = Self {
            last_daily: u32::from_le_bytes(data[..4].try_into()?),
            ..Self::default()
        };
        h.rows.copy_from_slice(data[4..].as_chunks::<4>().0);
        if h.rows.iter().any(|&[d, r, c, b]| {
            d > 200
                || r > 200
                || u16::from(c) + u16::from(b) > 100
                || (c == 0 && (d != 0 || r != 0 || b != 0))
        }) {
            return Err("invalid store history".into());
        }
        Ok(h)
    }
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        for &[d, r, c, b] in &self.rows {
            if c != 0 {
                lines.push(format!("{} - {c} credits (balance {b})", contents(d, r)));
            }
        }
        if lines.is_empty() {
            "No purchases recorded yet.".into()
        } else {
            lines.join("<CR>")
        }
    }
    fn record(&mut self, o: Offer, balance: i32, daily: Option<u32>) {
        self.rows.rotate_right(1);
        self.rows[0] = [o.dirt, o.rock, o.cost, balance as u8];
        if let Some(day) = daily {
            self.last_daily = day
        }
    }
}

fn contents(d: u8, r: u8) -> String {
    match (d, r) {
        (0, _) => format!("{r} Rock"),
        (_, 0) => format!("{d} Dirt"),
        _ => format!("{d} Dirt + {r} Rock"),
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Featured,
    Blocks,
    Bundles,
    History,
}
const TABS: [(Tab, &str, &str); 4] = [
    (Tab::Featured, "main", "Featured"),
    (Tab::Blocks, "locks", "Blocks"),
    (Tab::Bundles, "itempack", "Bundles"),
    (Tab::History, "token", "History"),
];

fn day_wib(seconds: u64) -> u32 {
    ((seconds + 7 * 3600) / 86400) as u32
}
fn today() -> ComfortResult<u32> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ComfortError::validation("invalid store clock"))?;
    Ok(day_wib(now.as_secs()))
}

#[derive(Default, Clone, Copy)]
pub(super) struct Shop {
    pub credits: i32,
    pub history: History,
    page: Option<(u64, u64)>,
    next_open: u64,
    tab: Tab,
    day: u32,
}

pub(super) fn handles(text: &str) -> bool {
    text.lines()
        .any(|l| matches!(l, "action|store" | "action|buy"))
}
fn result(message: &str) -> Arc<[u8]> {
    logon::purchase_result(message).into()
}
fn key(text: &str) -> Option<&str> {
    let mut lines = text.lines().filter(|l| !l.is_empty());
    if lines.next()? != "action|buy" {
        return None;
    }
    let item = lines.next()?.strip_prefix("item|")?;
    lines.next().is_none().then_some(item)
}

impl Shop {
    fn offers(&self) -> Vec<Offer> {
        match self.tab {
            Tab::Featured => {
                let mut offers = Vec::new();
                if self.history.last_daily < self.day {
                    offers.push(DAILY[self.day as usize % DAILY.len()])
                }
                offers.extend(BASIC);
                offers.push(BUNDLES[0]);
                offers
            }
            Tab::Blocks => [BASIC, BULK].concat(),
            Tab::Bundles => BUNDLES.to_vec(),
            Tab::History => vec![],
        }
    }

    fn open(&mut self, tab: Tab, tick: u64, hz: u64) -> ComfortResult<Arc<[u8]>> {
        if tick < self.next_open {
            return Ok(result("Please wait before reopening the store."));
        }
        self.next_open = tick.saturating_add(hz.div_ceil(2));
        let nonce = accounts::random_id()?.get();
        self.day = today()?;
        self.tab = tab;
        self.page = Some((nonce, tick.saturating_add(60 * hz)));
        let info = match tab {
            Tab::Featured if self.history.last_daily >= self.day => {
                "Daily deal claimed. Next reset at 00:00 WIB.".into()
            }
            Tab::Featured => "Daily deal resets at 00:00 WIB. One per account.".into(),
            Tab::Blocks => "Bulk packs include a quantity discount.".into(),
            Tab::Bundles => "Building kits include Dirt and Rock. Both must fit.".into(),
            Tab::History => self.history.summary(),
        };
        let mut page = format!(
            "set_description_text|Kelp Supply - {} test credits<CR>{info}\nenable_tabs|1|",
            self.credits
        );
        for (index, (category, name, label)) in TABS.iter().enumerate() {
            let selected = u8::from(*category == tab);
            write!(page,"\nadd_tab_button|{name}_menu|{label}|interface/large/gtps_shop_btn.rttex||{selected}|{index}|0|0||||-1|-1|||0|0|").unwrap();
        }
        for (index, o) in self.offers().iter().enumerate() {
            let daily = DAILY.iter().any(|d| d.key == o.key);
            let tag = if daily { "Daily - " } else { "" };
            let save = o.dirt + 3 * o.rock - o.cost;
            let desc = contents(o.dirt, o.rock);
            let note = if save > 0 {
                format!(" Save {save} credits.")
            } else {
                String::new()
            };
            let title = if o.dirt == 0 || o.rock == 0 {
                desc.clone()
            } else {
                o.label.into()
            };
            write!(page,"\nadd_button|kelp_{}_{nonce:016x}|{tag}{title}|interface/large/store_buttons/store_buttons2.rttex|{desc} for {} test credits.{note}|{index}|0|{}|0|||-1|-1||-1|-1||1||||||0|0|",o.key,o.cost,o.cost).unwrap();
        }
        Ok(
            logon::ordered_packets(&[&logon::credits(self.credits), &logon::store_page(&page)])
                .into(),
        )
    }

    fn take(&mut self, text: &str, tick: u64) -> Option<(Offer, u64)> {
        let (nonce, until) = self.page.take()?;
        if tick >= until {
            return None;
        }
        let item = key(text)?;
        self.offers()
            .into_iter()
            .find(|o| item == format!("kelp_{}_{nonce:016x}", o.key))
            .map(|o| (o, nonce))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn request(
        &mut self,
        store: &Store,
        ledger: Option<(&ledger::Ledger, &mut Vec<tools::Unconfirmed>)>,
        state: &mut EngineState,
        account: AccountId,
        id: PlayerId,
        text: &str,
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
        let mut actions = text.lines().filter_map(|l| l.strip_prefix("action|"));
        if actions.next() == Some("store") && actions.next().is_none() {
            return self.open(Tab::Featured, tick, hz);
        }
        if let Some(item) = key(text) {
            let navigation = item.strip_suffix("_menu").unwrap_or(item);
            if let Some((tab, _, _)) = TABS.iter().find(|(_, k, _)| *k == navigation) {
                return self.open(*tab, tick, hz);
            }
        }
        let Some((o, page)) = self.take(text, tick) else {
            return Ok(result("Offer expired or invalid. Reopen the store."));
        };
        let daily = DAILY.iter().any(|d| d.key == o.key).then_some(self.day);
        if daily.is_some() && self.day != today()? {
            return Ok(result("Daily deal changed. Reopen the store."));
        }
        let cost = i32::from(o.cost);
        if self.credits < cost {
            return Ok(result("Not enough test credits."));
        }
        let player = state
            .players
            .get_mut(&id)
            .ok_or_else(|| ComfortError::not_found("player"))?;
        let mut next = player.inventory.clone();
        for (raw, qty) in [(2, o.dirt), (10, o.rock)] {
            if qty == 0 {
                continue;
            }
            let item = ItemId::new(raw).unwrap();
            if next.count_of(item) + u32::from(qty) > 200
                || next.try_add(&state.items, item, qty.into()).is_err()
            {
                return Ok(result("Not enough backpack space."));
            }
        }
        let inventory = logon::inventory_frame(&next)?;
        let unconfirmed = || ComfortError::storage("purchase not confirmed");
        let expected = tools::snapshot(&next)?;
        let message = |credits: i32| {
            format!(
                "Received {}. Balance: {credits} test credits. Reopen the store or use /receipts.",
                contents(o.dirt, o.rock)
            )
        };
        if let Some((ledger, unconfirmed_changes)) = ledger {
            let order = ledger::Order {
                key: o.key,
                page,
                dirt: o.dirt.into(),
                rock: o.rock.into(),
                cost: o.cost.into(),
                day: daily,
            };
            let (purchase, ticket) = match ledger.purchase_later(account, order).await {
                Err(e) if e.kind() == ErrorKind::RateLimited => return Ok(result(e.message())),
                other => other?,
            };
            match purchase {
                ledger::Purchase::Done {
                    credits,
                    history,
                    mut bag,
                } => {
                    let mut expected = expected;
                    expected.sort_unstable();
                    bag.sort_unstable();
                    if bag != expected {
                        return Err(unconfirmed());
                    }
                    (self.credits, self.history) = (credits, history);
                    if let Some(ticket) = ticket {
                        // The buyer hears of it once it is stored.
                        player.inventory = next;
                        let message = message(credits);
                        unconfirmed_changes.push(tools::Unconfirmed {
                            ticket,
                            account,
                            change: tools::Change::Purchase { credits, message },
                        });
                        return Ok(Arc::from([]));
                    }
                }
                ledger::Purchase::Poor => return Ok(result("Not enough test credits.")),
                ledger::Purchase::Full => return Ok(result("Not enough backpack space.")),
                ledger::Purchase::Claimed => {
                    return Ok(result("Already purchased. Reopen the store."))
                }
            }
        } else {
            let mut history = self.history;
            history.record(o, self.credits - cost, daily);
            store
                .save_bag(account, expected, Some((self.credits, cost, history)))
                .await
                .map_err(|_| unconfirmed())?;
            self.credits -= cost;
            self.history = history;
        }
        player.inventory = next;
        Ok(logon::ordered_packets(&[
            &inventory,
            &logon::credits(self.credits),
            &logon::purchase_result(&message(self.credits)),
        ])
        .into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_expire_and_reject_changed_or_duplicate_fields() {
        let valid = "action|buy\nitem|kelp_dirt_0000000000000001";
        let mut shop = Shop::default();
        for altered in [
            format!("{valid}\nprice|0"),
            format!("{valid}\nitem|other"),
            format!("{valid}\naction|buy"),
            valid.replace("0001", "0002"),
        ] {
            shop.page = Some((1, 60));
            assert!(shop.take(&altered, 1).is_none());
            assert!(shop.take(valid, 1).is_none());
        }
        shop.page = Some((1, 60));
        assert!(shop.take(valid, 60).is_none());
        shop.page = Some((1, 60));
        assert_eq!(shop.take(valid, 59).unwrap().0.cost, 10);
        assert!(shop.take(valid, 59).is_none());
    }

    #[tokio::test]
    async fn denied_buys_do_not_charge_or_grant() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("STOREQA")?;
        let (x, y) = terrain::landing(state, &world)?.unwrap();
        let id = state.spawn_player(SessionId::new(1).unwrap(), world, x, y)?;
        player::equip(state, id)?;
        let account = AccountId::new(1).unwrap();
        let unavailable = Store::Files(std::env::current_exe()?);
        let buy = "action|buy\nitem|kelp_dirt_0000000000000001";
        let dirt = ItemId::new(2).unwrap();
        for (credits, held) in [(9, 0), (100, 0), (100, 195)] {
            let mut shop = Shop {
                credits,
                page: Some((1, 60)),
                ..Shop::default()
            };
            if held > 0 {
                state
                    .players
                    .get_mut(&id)
                    .unwrap()
                    .inventory
                    .try_add(&state.items, dirt, held)?;
            }
            let reply = shop
                .request(&unavailable, None, state, account, id, buy, 1)
                .await;
            if credits == 100 && held == 0 {
                assert!(reply.is_err())
            } else {
                assert!(reply?.starts_with(&[4, 0, 0, 0, 1]))
            }
            assert_eq!(shop.credits, credits);
            assert_eq!(state.players[&id].inventory.count_of(dirt), u32::from(held));
        }
        Ok(())
    }

    #[test]
    fn daily_reset_and_history_bounds() {
        assert_eq!(day_wib(17 * 3600 - 1), 0);
        assert_eq!(day_wib(17 * 3600), 1);
        let mut h = History::default();
        for i in 1..=6 {
            h.record(BASIC[0], 100 - i * 10, None)
        }
        assert_eq!(h.rows[4][3], 80);
        assert_eq!(History::decode(&h.encode()).unwrap(), h);
        assert!(History::decode(&[0; 23]).is_err());
    }

    #[tokio::test]
    async fn daily_limit_survives_reload_and_bundles_are_atomic() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("SALE")?;
        let (x, y) = terrain::landing(state, &world)?.unwrap();
        let id = state.spawn_player(SessionId::new(1).unwrap(), world, x, y)?;
        player::equip(state, id)?;
        let account = accounts::random_id()?;
        let dir = std::env::temp_dir()
            .canonicalize()?
            .join(format!("supply-{}", account.get()));
        accounts::initialize(&dir)?;
        let store = Store::Files(dir.clone());
        let day = today()?;
        let mut shop = Shop {
            credits: 100,
            day,
            page: Some((1, 60)),
            ..Shop::default()
        };
        let daily = shop.offers()[0];
        let buy = format!("action|buy\nitem|kelp_{}_0000000000000001", daily.key);
        let response = shop
            .request(&store, None, state, account, id, &buy, 1)
            .await?;
        assert!(response.starts_with(b"KLP3"));
        let saved = store.bag(account).await?;
        assert_eq!(saved.1, 100 - i32::from(daily.cost));
        assert_eq!(saved.2.last_daily, day);
        let mut restored = Shop {
            credits: saved.1,
            history: saved.2,
            day,
            page: Some((1, 60)),
            ..Shop::default()
        };
        assert!(restored.take(&buy, 2).is_none());
        restored.day += 1;
        assert_eq!(restored.offers().len(), 4);
        let rock = ItemId::new(10).unwrap();
        let dirt = ItemId::new(2).unwrap();
        state.players.get_mut(&id).unwrap().inventory.try_add(
            &state.items,
            rock,
            200 - u16::from(daily.rock),
        )?;
        restored.tab = Tab::Bundles;
        restored.page = Some((2, 60));
        let reply = restored
            .request(
                &store,
                None,
                state,
                account,
                id,
                "action|buy\nitem|kelp_camp_0000000000000002",
                3,
            )
            .await?;
        assert!(reply.windows(16).any(|s| s == b"Not enough backp"));
        assert_eq!(
            state.players[&id].inventory.count_of(dirt),
            u32::from(daily.dirt)
        );
        assert_eq!(store.bag(account).await?, saved);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
