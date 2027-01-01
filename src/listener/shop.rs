//! Native Kelp Supply. Prices and grants are resolved from the current page.
use super::blocks::Kind;
use super::cases::Form;
use super::wares::{self, Shelf, Ware};
use super::*;
use crate::logon;
use std::fmt::Write;

#[derive(Clone, Copy)]
struct Offer {
    key: &'static str,
    label: &'static str,
    goods: Goods,
    cost: u32,
}
/// Most kinds of things in one pack.
pub(super) const KINDS: usize = 16;
/// Items and how many of them. Unused places are zero.
type Goods = [(u16, u8); KINDS];

const fn goods(some: &[(u16, u8)]) -> Goods {
    let (mut all, mut n) = ([(0, 0); KINDS], 0);
    while n < some.len() {
        all[n] = some[n];
        n += 1;
    }
    all
}

const fn pack(key: &'static str, label: &'static str, dirt: u8, rock: u8, cost: u32) -> Offer {
    Offer {
        key,
        label,
        goods: goods(&[(2, dirt), (10, rock)]),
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
    /// Most recent first.
    pub(super) rows: [Row; 5],
}
#[derive(Default, Debug, PartialEq, Clone, Copy)]
pub(super) struct Row {
    pub(super) goods: Goods,
    pub(super) cost: u32,
}

impl History {
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        for row in &self.rows {
            if row.cost != 0 {
                let (what, cost) = (contents(&row.goods), row.cost);
                lines.push(format!("{what} - {cost} gems"));
            }
        }
        if lines.is_empty() {
            "No purchases recorded yet.".into()
        } else {
            lines.join("<CR>")
        }
    }
}

fn contents(goods: &Goods) -> String {
    let some = goods.iter().filter(|(_, n)| *n > 0);
    let named =
        some.map(|&(id, n)| format!("{n} {}", blocks::name(id.into()).unwrap_or("item".into())));
    named.collect::<Vec<_>>().join(" + ")
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Featured,
    Blocks,
    Bundles,
    History,
    /// Walls, plants and platforms. Needs [`blocks`].
    Decor,
}
const TABS: [(Tab, &str, &str); 5] = [
    (Tab::Featured, "main", "Home"),
    (Tab::Blocks, "locks", "Blocks"),
    (Tab::Bundles, "itempack", "Bundles"),
    (Tab::History, "token", "History"),
    (Tab::Decor, "bigitems", "Decor"),
];

fn use_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Solid => "A solid block to build with.",
        Kind::Decor => "Decoration. Players walk past it.",
        Kind::Platform => "Stand on it, or jump through it from below.",
        Kind::Sign => "Place it, then use the wrench on it to write something.",
        Kind::Door => "Leads to a world or another door. Set it up with the wrench.",
        Kind::Marker => "Doors can lead to it. Give it an ID with the wrench.",
        Kind::Board => "Players post on it with the wrench. You decide what stays.",
        Kind::Mailbox | Kind::SolidMailbox => {
            "Players leave letters with the wrench. Only you can read them."
        }
        Kind::Dice => "Punch it to throw. The wrench shows the last throws.",
        Kind::Case(Form::Gifts) => {
            "Players use items on it to give them to you. Only you can take them out."
        }
        Kind::Case(Form::Mannequin) => {
            "Dress it with clothes from your backpack, or swap outfits with it."
        }
        Kind::Case(_) => "Use an item on it to show it to everyone. You can take it back.",
        Kind::Vending => "Sells your goods for gems, also while you are away.",
        Kind::Locker => "Keeps your goods safe. Use items on it, or open it with the wrench.",
        Kind::Provides => "Gives something every few hours. Punch it to collect.",
        Kind::Oven => "Cook in it. The wrench opens the cookbook.",
        Kind::Hurts => "Sends players back who touch it.",
        Kind::Checkpoint => "Players who touch it come back to it.",
        Kind::Switch | Kind::SolidSwitch => "Punch it to turn it on or off.",
        Kind::Gate => "Stops players. Punch it to open or close it.",
        Kind::Weather(_) => "Punch it to give your world this weather. One at a time.",
        Kind::Lock => "Protects the tiles around it. The wrench says who may build there.",
        Kind::Sewing => "Makes clothes of cloth. The wrench opens the pattern book.",
        Kind::Mixer => "Mixes what you drop into it. The wrench shows its recipes.",
        Kind::Forge => "Heat it with Nuclear Fuel. An anvil belongs to its left.",
        Kind::Anvil => "Makes blades and jewelry beside a hot forge. The wrench shows how.",
        Kind::Worm => "Makes silk every day if you feed it. The wrench shows how it is.",
        Kind::Cage => "Makes battle pets. The wrench opens it.",
        Kind::Trainer => "Fights your battle pets.",
        Kind::Steam(role) => role.purpose(),
        Kind::Synth => "Makes synthetic chemicals, with ten tanks to its right.",
        Kind::Tank => "Ten of them belong to the right of a Chemsynth Processor.",
        Kind::Sky(_) => "Set its weather up with the wrench, then punch it.",
        Kind::Wall => "Goes behind other blocks. Break the wall that is there first.",
    }
}
/// Second half of the text a client shows before a purchase.
fn purpose(o: &Offer) -> &'static str {
    if let Some(block) = blocks::find(o.goods[0].0.into()) {
        return use_of(block.kind);
    }
    match (o.goods[0].1, o.goods[1].1) {
        (_, 0) => "Soil for floors, hills and farms.",
        (0, _) => "Hard to miss and good for walls.",
        _ => "Both materials for one small building. All of it has to fit into your bag.",
    }
}

/// A page of the store with the tabs and the layout that clients know.
fn original(shelf: Shelf, nonce: u64) -> String {
    let mut page = String::from("set_description_text|");
    page += match shelf {
        Shelf::Home => "Welcome to the `2Kelp Store``! Select the item you'd like more info on.",
        Shelf::Locks => {
            "`2Locks And Stuff!``  Select the item you'd like more info on, or BACK to go back."
        }
        Shelf::Packs => {
            "`2Item Packs!``  Select the item you'd like more info on, or BACK to go back."
        }
        Shelf::Awesome => {
            "`2Awesome Items!``  Select the item you'd like more info on, or BACK to go back."
        }
        Shelf::Weather => {
            "`2Weather Machines!``  Select the item you'd like more info on, or BACK to go back."
        }
    };
    page += "\nenable_tabs|1|";
    for (tab, name, label, picture) in wares::TABS {
        let on = u8::from(tab == shelf);
        write!(page, "\nadd_tab_button|{name}_menu|{label}|interface/large/btn_shop2.rttex||{on}|{picture}|0|0||||-1|-1|||0|0|CustomParams:|").unwrap();
    }
    for w in wares::on(shelf) {
        let (_, x, y) = w.picture;
        let all = goods(w.goods);
        let (get, file) = (contents(&all).replace(" + ", ", "), w.file());
        write!(page, "\nadd_button|kelp_{}_{nonce:016x}|`o{}``|{file}|`2You Get:`` {get}.<CR><CR>`5Description:`` {}|{x}|{y}|{}|0|||-1|-1||-1|-1||1||||||0|0|CustomParams:|", w.key, w.label, about(w), w.cost).unwrap();
    }
    page
}
/// What a pack is good for, in the words that Kelp has for it everywhere.
fn about(w: &Ware) -> String {
    let [(id, _)] = w.goods else {
        return "Everything for one theme. All of it has to fit into your backpack.".into();
    };
    let raw = u32::from(*id);
    if let Some(block) = blocks::find(raw) {
        return use_of(block.kind).into();
    }
    let told = super::abilities::told(*id).to_string();
    match (told.is_empty(), blocks::cloth(raw).is_some()) {
        (false, _) => told,
        (true, true) => "Something to wear. Tap it in your backpack to put it on.".into(),
        (true, false) => "Pick it in your backpack, then use it on a tile or a player.".into(),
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
    /// Whether [`blocks`] are sold.
    more: bool,
    /// Whether it is the store of the original game.
    original: bool,
    shelf: Shelf,
}

pub(super) fn handles(text: &str) -> bool {
    text.lines()
        .any(|l| matches!(l, "action|store" | "action|buy"))
}
/// The text of an answer made by [`result`].
fn refusal(reply: &[u8]) -> Option<&str> {
    let start = 67 + "OnStorePurchaseResult".len() + 6;
    std::str::from_utf8(reply.get(start..)?).ok()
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
        if self.original {
            let offer = |w: &'static Ware| Offer {
                key: w.key,
                label: w.label,
                goods: goods(w.goods),
                cost: w.cost,
            };
            return wares::on(self.shelf).map(offer).collect();
        }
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
            Tab::Blocks => {
                let mut offers = [BASIC, BULK].concat();
                offers.extend(self.packs(|kind| kind == Kind::Solid));
                offers
            }
            Tab::Decor => self.packs(|kind| kind != Kind::Solid),
            Tab::Bundles => BUNDLES.to_vec(),
            Tab::History => vec![],
        }
    }

    fn packs(&self, wanted: impl Fn(Kind) -> bool) -> Vec<Offer> {
        let all = blocks::BLOCKS
            .iter()
            .filter_map(|b| blocks::find(b.id.into()))
            .filter(|b| self.more && wanted(b.kind));
        let offer = |b: &blocks::Block| Offer {
            key: b.key,
            label: b.name,
            goods: goods(&[(b.id, b.pack())]),
            cost: b.price.into(),
        };
        all.map(offer).collect()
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
        if self.original {
            let page = original(self.shelf, nonce);
            let credits = logon::credits(self.credits);
            return Ok(logon::ordered_packets(&[&credits, &logon::store_page(&page)]).into());
        }
        let info = match tab {
            Tab::Featured if self.history.last_daily >= self.day => {
                "You already have today's deal. The next one starts at 00:00 WIB.".into()
            }
            Tab::Featured => "Pick something to see more about it. The first pack is the deal of the day, once per account until 00:00 WIB.".into(),
            Tab::Blocks => "Single materials. Bigger packs cost less for each block.".into(),
            Tab::Decor => "Walls, plants and platforms.".into(),
            Tab::Bundles => "Everything for one building.".into(),
            Tab::History => self.history.summary(),
        };
        let mut page = format!(
            "set_description_text|Kelp Supply - {} gems<CR>{info}\nenable_tabs|1|",
            self.credits
        );
        for (index, (category, name, label)) in TABS.iter().enumerate() {
            if *category == Tab::Decor && !self.more {
                continue;
            }
            let selected = u8::from(*category == tab);
            write!(page,"\nadd_tab_button|{name}_menu|{label}|interface/large/gtps_shop_btn.rttex||{selected}|{index}|0|0||||-1|-1|||0|0|").unwrap();
        }
        for (index, o) in self.offers().iter().enumerate() {
            let daily = DAILY.iter().any(|d| d.key == o.key);
            let tag = if daily { "Today: " } else { "" };
            // What dirt and rock cost in the smallest packs.
            let single = |&(id, n): &(u16, u8)| match id {
                2 => u32::from(n),
                10 => 3 * u32::from(n),
                _ => 0,
            };
            let single: u32 = o.goods.iter().map(single).sum();
            let save = single.saturating_sub(o.cost);
            let desc = contents(&o.goods);
            let note = if save > 0 {
                format!("<CR><CR>Costs {save} gems less than the same blocks one by one.")
            } else {
                String::new()
            };
            let title = if o.goods[..2].iter().any(|(_, n)| *n == 0) {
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
        self.more = ledger.sells_blocks();
        self.original = ledger.sells_original();
        let hz = u64::from(state.config.engine.tick_rate_hz.max(1));
        let mut actions = text.lines().filter_map(|l| l.strip_prefix("action|"));
        if actions.next() == Some("store") && actions.next().is_none() {
            self.shelf = Shelf::Home;
            return self.open(Tab::Featured, tick, hz);
        }
        if let Some(item) = key(text) {
            let navigation = item.strip_suffix("_menu").unwrap_or(item);
            let shelf = wares::TABS.iter().find(|t| t.1 == navigation);
            if let Some(shelf) = shelf.filter(|_| self.original) {
                self.shelf = shelf.0;
                return self.open(Tab::Featured, tick, hz);
            }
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
        let who = (account, id);
        self.settle(
            ledger,
            unconfirmed_changes,
            state,
            who,
            o,
            (page, daily, false),
        )
        .await
    }

    /// Buys one kind of item from a dialog. Returns what to tell the player.
    pub(super) async fn buy(
        &mut self,
        ledger: &ledger::Ledger,
        changes: &mut Vec<tools::Unconfirmed>,
        state: &mut EngineState,
        who: (AccountId, PlayerId),
        (label, one, cost): (&'static str, (u16, u8), u32),
    ) -> ComfortResult<String> {
        let o = Offer {
            key: "item",
            label,
            goods: goods(&[one]),
            cost,
        };
        let page = accounts::random_id()?.get();
        let before = self.credits;
        let reply = self
            .settle(ledger, changes, state, who, o, (page, None, true))
            .await?;
        Ok(match self.credits < before {
            true => format!("You bought {}.", contents(&o.goods)),
            // The only other answer is a refusal with its reason.
            false => refusal(&reply).unwrap_or("That did not work.").to_owned(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn settle(
        &mut self,
        ledger: &ledger::Ledger,
        unconfirmed_changes: &mut Vec<tools::Unconfirmed>,
        state: &mut EngineState,
        (account, id): (AccountId, PlayerId),
        o: Offer,
        (page, daily, quiet): (u64, Option<u32>, bool),
    ) -> ComfortResult<Arc<[u8]>> {
        let cost = i32::try_from(o.cost).unwrap_or(i32::MAX);
        if self.credits < cost {
            if self.original {
                let short = i64::from(o.cost) - i64::from(self.credits);
                let text = format!(
                    "You can't afford `0{}``!  You're `${short}`` Gems short.",
                    o.label
                );
                return Ok(result(&text));
            }
            return Ok(result("Not enough gems."));
        }
        let player = state
            .players
            .get_mut(&id)
            .ok_or_else(|| ComfortError::not_found("player"))?;
        let mut next = player.inventory.clone();
        for (raw, qty) in o.goods {
            if qty == 0 {
                continue;
            }
            let item = ItemId::new(raw.into()).unwrap();
            if next.count_of(item) + u32::from(qty) > 200
                || next.try_add(&state.items, item, qty.into()).is_err()
            {
                return Ok(result("Not enough backpack space."));
            }
        }
        let inventory = logon::inventory_frame(&next)?;
        let unconfirmed = || ComfortError::storage("purchase not confirmed");
        let expected = tools::snapshot(&next)?;
        let original = self.original && !quiet;
        let message = |credits: i32| {
            if original {
                return format!(
                    "You've purchased `0{}`` for `${}`` Gems.\nYou have `${credits}`` Gems left.\n\n`5Received: ``{}",
                    o.label,
                    o.cost,
                    contents(&o.goods).replace(" + ", ", ")
                );
            }
            format!(
                "Received {}. Balance: {credits} gems. Reopen the store or use /receipts.",
                contents(&o.goods)
            )
        };
        {
            let order = ledger::Order {
                key: o.key,
                page,
                goods: o.goods.map(|(id, n)| (id, n.into())).to_vec(),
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
                            change: tools::Change::Purchase {
                                credits,
                                message,
                                quiet,
                            },
                        });
                        return Ok(Arc::from([]));
                    }
                }
                ledger::Purchase::Poor => return Ok(result("Not enough gems.")),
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
        let id = terrain::enter(state, 1, &world, (x, y))?;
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
        assert_eq!(saved.1, 100 - daily.cost as i32);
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
            200 - u16::from(daily.goods[1].1),
        )?;
        restored.tab = Tab::Bundles;
        restored.page = Some((2, 60));
        let camp = "action|buy\nitem|kelp_camp_0000000000000002";
        let reply = restored
            .request(&ledger, &mut later, state, account, id, camp, 3)
            .await?;
        assert!(reply.windows(16).any(|s| s == b"Not enough backp"));
        let held = state.players[&id].inventory.count_of(dirt);
        assert_eq!(held, u32::from(daily.goods[0].1));
        assert_eq!(ledger.bag(account).await?, saved);
        Ok(())
    }
}
