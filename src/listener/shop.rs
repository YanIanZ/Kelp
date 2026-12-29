//! One short-lived, single-use catalog per in-world player.
use super::*;
use crate::logon;
use std::fmt::Write;

struct Offer {
    key: &'static str,
    label: &'static str,
    item: u64,
    amount: u16,
    cost: i32,
}
const OFFERS: [Offer; 2] = [
    Offer {
        key: "dirt",
        label: "Dirt",
        item: 2,
        amount: 10,
        cost: 10,
    },
    Offer {
        key: "rock",
        label: "Rock",
        item: 10,
        amount: 5,
        cost: 15,
    },
];

#[derive(Default, Clone, Copy)]
pub(super) struct Shop {
    pub credits: i32,
    page: Option<(u64, u64)>,
    next_open: u64,
}

pub(super) fn handles(text: &str) -> bool {
    text.lines()
        .any(|l| matches!(l, "action|store" | "action|buy"))
}

fn result(message: &str) -> Arc<[u8]> {
    logon::purchase_result(message).into()
}

impl Shop {
    fn open(&mut self, tick: u64, hz: u64) -> ComfortResult<Arc<[u8]>> {
        if tick < self.next_open {
            return Ok(result("Please wait before reopening the store."));
        }
        self.next_open = tick.saturating_add(hz.div_ceil(2));
        let nonce = accounts::random_id()?.get();
        self.page = Some((nonce, tick.saturating_add(60 * hz)));
        let mut page=format!("set_description_text|Kelp Supply - Balance: {} test credits. No real payments.\nenable_tabs|0|",self.credits);
        for (index, o) in OFFERS.iter().enumerate() {
            write!(page,"\nadd_button|kelp_{}_{nonce:016x}|{} x{}|interface/large/store_buttons/store_buttons2.rttex|Add {} {} to your backpack for {} test credits.|{index}|0|{}|0|||-1|-1||-1|-1||1||||||0|0|",o.key,o.label,o.amount,o.amount,o.label,o.cost,o.cost).unwrap();
        }
        Ok(
            logon::ordered_packets(&[&logon::credits(self.credits), &logon::store_page(&page)])
                .into(),
        )
    }

    fn take(&mut self, text: &str, tick: u64) -> Option<&'static Offer> {
        let (nonce, until) = self.page.take()?;
        if tick >= until {
            return None;
        }
        let mut fields = text.lines().filter(|l| !l.is_empty());
        if fields.next()? != "action|buy" {
            return None;
        }
        let item = fields.next()?.strip_prefix("item|")?;
        if fields.next().is_some() {
            return None;
        }
        OFFERS
            .iter()
            .find(|o| item == format!("kelp_{}_{nonce:016x}", o.key))
    }

    pub(super) async fn request(
        &mut self,
        store: &Store,
        state: &mut EngineState,
        account: AccountId,
        id: PlayerId,
        text: &str,
        tick: u64,
    ) -> ComfortResult<Arc<[u8]>> {
        let mut actions = text.lines().filter_map(|l| l.strip_prefix("action|"));
        if actions.next() == Some("store") && actions.next().is_none() {
            return self.open(tick, u64::from(state.config.engine.tick_rate_hz.max(1)));
        }
        let Some(o) = self.take(text, tick) else {
            return Ok(result("Offer expired or invalid. Reopen the store."));
        };
        if self.credits < o.cost {
            return Ok(result("Not enough test credits."));
        }
        let player = state
            .players
            .get_mut(&id)
            .ok_or_else(|| ComfortError::not_found("player"))?;
        let mut next = player.inventory.clone();
        let item = ItemId::new(o.item).unwrap();
        if next.count_of(item) + u32::from(o.amount) > 200
            || next.try_add(&state.items, item, o.amount).is_err()
        {
            return Ok(result("Not enough backpack space."));
        }
        let inventory = logon::inventory_frame(&next)?;
        store
            .save_bag(
                account,
                tools::snapshot(&next)?,
                Some((self.credits, o.cost)),
            )
            .await
            .map_err(|_| ComfortError::storage("purchase not confirmed"))?;
        player.inventory = next;
        self.credits -= o.cost;
        let message = format!(
            "Received {} {}. Balance: {} test credits. Reopen the store for another offer.",
            o.amount, o.label, self.credits
        );
        Ok(logon::ordered_packets(&[
            &inventory,
            &logon::credits(self.credits),
            &logon::purchase_result(&message),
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
        assert_eq!(shop.take(valid, 59).unwrap().cost, 10);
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
                next_open: 0,
            };
            if held > 0 {
                state
                    .players
                    .get_mut(&id)
                    .unwrap()
                    .inventory
                    .try_add(&state.items, dirt, held)?;
            }
            let reply = shop.request(&unavailable, state, account, id, buy, 1).await;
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
}
