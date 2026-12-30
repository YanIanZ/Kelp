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
    (Tab::Featured, "main", "Home"),
    (Tab::Blocks, "locks", "Blocks"),
    (Tab::Bundles, "itempack", "Bundles"),
    (Tab::History, "token", "History"),
];

/// Second half of the text a client shows before a purchase.
fn purpose(o: &Offer) -> &'static str {
    match (o.dirt, o.rock) {
        (_, 0) => "Soil for floors, hills and farms.",
        (0, _) => "Hard to miss and good for walls.",
        _ => "Both materials for one small building. All of it has to fit into your bag.",
    }
}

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
                "You already have today's deal. The next one starts at 00:00 WIB.".into()
            }
            Tab::Featured => "Pick something to see more about it. The first pack is the deal of the day, once per account until 00:00 WIB.".into(),
            Tab::Blocks => "Single materials. Bigger packs cost less for each block.".into(),
            Tab::Bundles => "Everything for one building.".into(),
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
            let tag = if daily { "Today: " } else { "" };
            let save = o.dirt + 3 * o.rock - o.cost;
            let desc = contents(o.dirt, o.rock);
            let note = if save > 0 {
                format!("<CR><CR>Costs {save} credits less than the same blocks one by one.")
            } else {
                String::new()
            };
            let title = if o.dirt == 0 || o.rock == 0 {
                desc.clone()
            } else {
                o.label.into()
            };
            write!(page,"\nadd_button|kelp_{}_{nonce:016x}|{tag}{title}|interface/large/store_buttons/store_buttons2.rttex|`2You get:`` {desc}.<CR><CR>`5Description:`` {}{note}|{index}|0|{}|0|||-1|-1||-1|-1||1||||||0|0|",o.key,purpose(o),o.cost).unwrap();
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
        ledger: &ledger::Ledger,
        unconfirmed_changes: &mut Vec<tools::Unconfirmed>,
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
        {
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

    /// A player in a world, with 100 credits.
    async fn buyer(
        ledger: &ledger::Ledger,
        engine: &mut ComfortEngine,
    ) -> Result<(AccountId, PlayerId)> {
        let state = engine.state_mut();
        let world = WorldId::parse("STOREQA")?;
        ledger.enter(state, &world, None).await?;
        let (x, y) = terrain::safe_position(state, &world, None)?.unwrap();
        let id = state.spawn_player(SessionId::new(1).unwrap(), world, x, y)?;
        player::equip(state, id)?;
        let account = AccountId::new(1).unwrap();
        ledger.bag(account).await?;
        Ok((account, id))
    }

    #[tokio::test]
    async fn denied_buys_do_not_charge_or_grant() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        let (account, id) = buyer(&ledger, &mut engine).await?;
        let state = engine.state_mut();
        let buy = "action|buy\nitem|kelp_dirt_0000000000000001";
        let dirt = ItemId::new(2).unwrap();
        for (credits, held) in [(9, 0), (100, 195)] {
            let mut shop = Shop {
                credits,
                page: Some((1, 60)),
                ..Shop::default()
            };
            let items = &state.items;
            if held > 0 {
                let bag = &mut state.players.get_mut(&id).unwrap().inventory;
                bag.try_add(items, dirt, held)?;
            }
            let mut later = Vec::new();
            let reply = shop
                .request(&ledger, &mut later, state, account, id, buy, 1)
                .await?;
            assert!(reply.starts_with(&[4, 0, 0, 0, 1]) && later.is_empty());
            assert_eq!(shop.credits, credits);
            assert_eq!(state.players[&id].inventory.count_of(dirt), u32::from(held));
        }
        assert_eq!(ledger.bag(account).await?.1, 100);
        Ok(())
    }

    #[test]
    fn daily_reset_follows_the_time_zone() {
        assert_eq!(day_wib(17 * 3600 - 1), 0);
        assert_eq!(day_wib(17 * 3600), 1);
    }

    #[tokio::test]
    async fn daily_deals_are_sold_once_and_bundles_whole() -> Result<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let ledger = ledger::Ledger::unreliable(ledger::Options::default()).await?;
        let (account, id) = buyer(&ledger, &mut engine).await?;
        let state = engine.state_mut();
        let day = today()?;
        let mut shop = Shop {
            credits: 100,
            day,
            page: Some((1, 60)),
            ..Shop::default()
        };
        let daily = shop.offers()[0];
        let buy = format!("action|buy\nitem|kelp_{}_0000000000000001", daily.key);
        let mut later = Vec::new();
        let reply = shop
            .request(&ledger, &mut later, state, account, id, &buy, 1)
            .await?;
        assert!(reply.is_empty() && later.len() == 1, "told once stored");
        assert!(ledger.store_edits().await.is_empty());
        let saved = ledger.bag(account).await?;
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
        let (rock, dirt) = (ItemId::new(10).unwrap(), ItemId::new(2).unwrap());
        state.players.get_mut(&id).unwrap().inventory.try_add(
            &state.items,
            rock,
            200 - u16::from(daily.rock),
        )?;
        restored.tab = Tab::Bundles;
        restored.page = Some((2, 60));
        let camp = "action|buy\nitem|kelp_camp_0000000000000002";
        let reply = restored
            .request(&ledger, &mut later, state, account, id, camp, 3)
            .await?;
        assert!(reply.windows(16).any(|s| s == b"Not enough backp"));
        let held = state.players[&id].inventory.count_of(dirt);
        assert_eq!(held, u32::from(daily.dirt));
        assert_eq!(ledger.bag(account).await?, saved);
        Ok(())
    }
}
