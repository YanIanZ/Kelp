//! Who may knock how often, by the address packets really come from. Nothing a client
//! says about itself is used. Rates come from Comfort's Shield, whose tables are bounded
//! and forget addresses after a minute.
use super::{exposure, LIMIT};
use comfort::core::ShieldConfig;
use comfort::prelude::*;
use std::net::IpAddr;

/// Connections of one address that have not logged in.
const WAITING_EACH: usize = 4;
/// The same for everybody. The rest of the slots stays free for logins under way.
const WAITING_ALL: usize = LIMIT / 2;
/// What a refused login costs, in connection attempts.
const REFUSED: u32 = 5;

pub(super) struct Door {
    shield: ShieldEngine,
    from: [Option<IpAddr>; LIMIT],
    /// Connections of one address, for example of a family behind one router.
    each: usize,
    /// Those of them that have not logged in.
    waiting: usize,
    pub refused: u64,
}

impl Door {
    /// If only this machine is served, everybody has the same address, and limits for
    /// each one would only hinder tests.
    pub fn new(each: usize, local: bool) -> Self {
        // One attempt costs two, so 20 at once and then one every second.
        let strict = ShieldConfig {
            limiter_table_capacity: 4_096,
            per_ip_rps: 2,
            per_ip_burst: 40,
            per_subnet_rps: 20,
            per_subnet_burst: 200,
            pre_auth_global_rps: 100,
            ..ShieldConfig::default()
        };
        Self {
            shield: ShieldEngine::new(
                if local {
                    ShieldConfig::default()
                } else {
                    strict
                },
                0,
            ),
            from: [None; LIMIT],
            each,
            waiting: if local { LIMIT } else { WAITING_EACH },
            refused: 0,
        }
    }
    /// Reads `KELP_CONNECTIONS_PER_ADDRESS`, 8 by default.
    pub fn each(value: Option<String>) -> super::Result<usize> {
        let Some(value) = value else {
            return Ok(8);
        };
        match value.parse() {
            Ok(n) if (1..=LIMIT).contains(&n) => Ok(n),
            _ => Err("KELP_CONNECTIONS_PER_ADDRESS must be 1 to 64".into()),
        }
    }

    pub fn address(&self, slot: usize) -> Option<IpAddr> {
        self.from[slot]
    }

    /// A new connection. `waiting` tells which slots have not logged in.
    pub fn connect(
        &mut self,
        slot: usize,
        from: IpAddr,
        waiting: impl Fn(usize) -> bool,
        now: u64,
    ) -> ComfortResult<()> {
        let from = exposure::plain(from);
        let open = |i: &usize| *i != slot && self.from[*i].is_some();
        let same = |i: &usize| open(i) && self.from[*i] == Some(from);
        let count = |f: &dyn Fn(&usize) -> bool| (0..LIMIT).filter(f).count();
        let result = if count(&same) >= self.each {
            Err("too many connections from one address")
        } else if count(&|i| same(i) && waiting(*i)) >= self.waiting {
            Err("too many logins under way from one address")
        } else if count(&|i| open(i) && waiting(*i)) >= WAITING_ALL {
            Err("too many logins under way")
        } else {
            Ok(())
        };
        let result = result.map_err(ComfortError::rate_limited).and_then(|()| {
            let all = count(&open);
            self.shield
                .check_connection_admission(from, all, LIMIT, now)
        });
        match result {
            Ok(()) => self.from[slot] = Some(from),
            Err(_) => self.refused += 1,
        }
        result
    }
    /// A login failed. Trying tickets or tokens uses up the attempts of an address.
    pub fn failed(&mut self, slot: usize, now: u64) {
        if let Some(from) = self.from[slot] {
            let _ = self.shield.check_pre_auth(from, 2 * REFUSED, now);
        }
    }
    pub fn leave(&mut self, slot: usize) {
        self.from[slot] = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ip(n: u32) -> IpAddr {
        Ipv4Addr::from(0x0a08_0000 + n).into()
    }

    #[test]
    fn one_address_cannot_take_every_place_but_a_family_can_play() {
        let mut door = Door::new(8, false);
        // Eight people behind one router, one after another.
        for slot in 0..8 {
            assert!(door.connect(slot, ip(1), |_| false, 0).is_ok());
        }
        assert!(door.connect(8, ip(1), |_| false, 0).is_err());
        assert!(door.connect(8, ip(2), |_| false, 0).is_ok());
        door.leave(0);
        assert!(door.connect(0, ip(1), |_| false, 10_000).is_ok());
        // Written differently it is still the same address.
        let mapped = Ipv4Addr::new(10, 8, 0, 1).to_ipv6_mapped();
        assert!(door.connect(9, mapped.into(), |_| false, 20_000).is_err());
        assert_eq!(door.refused, 2);
        let other: Ipv6Addr = "2001:db8::1".parse().unwrap();
        assert!(door.connect(9, other.into(), |_| false, 20_000).is_ok());
    }

    #[test]
    fn connections_that_never_log_in_are_bounded() {
        let mut door = Door::new(LIMIT, false);
        for slot in 0..WAITING_EACH {
            assert!(door.connect(slot, ip(1), |_| true, 0).is_ok());
        }
        assert!(door.connect(60, ip(1), |_| true, 0).is_err());
        // Many addresses in many networks fill half of the places and no more.
        for slot in WAITING_EACH..WAITING_ALL {
            let from = ip(slot as u32 * 256);
            assert!(door.connect(slot, from, |_| true, 1_000).is_ok(), "{slot}");
        }
        assert!(door.connect(60, ip(65_000), |_| true, 1_000).is_err());
        assert!(door.connect(60, ip(65_000), |i| i > 0, 1_000).is_ok());
    }

    #[test]
    fn attempts_run_out_come_back_and_are_forgotten() {
        let mut door = Door::new(8, false);
        let attempts = |door: &mut Door, from, now| {
            let mut n = 0;
            while door.connect(0, from, |_| false, now).is_ok() {
                door.leave(0);
                n += 1;
            }
            n
        };
        assert_eq!(attempts(&mut door, ip(1), 0), 20);
        assert_eq!(attempts(&mut door, ip(1), 5_000), 5);
        // Refused logins use them up faster.
        assert!(door.connect(0, ip(300), |_| true, 5_000).is_ok());
        for _ in 0..3 {
            door.failed(0, 5_000);
        }
        door.leave(0);
        assert_eq!(attempts(&mut door, ip(300), 5_000), 4);
        // Thousands of addresses do not grow the table without end.
        for n in 0..10_000 {
            let _ = door.connect(0, ip(n * 256), |_| false, 5_000 + u64::from(n));
            door.leave(0);
        }
        assert!(door.shield.snapshot().tracked_ips <= 4_096);
        assert_eq!(attempts(&mut door, ip(1), 200_000), 20);
    }

    #[test]
    fn the_number_for_each_address_is_validated() {
        assert_eq!(Door::each(None).unwrap(), 8);
        assert_eq!(Door::each(Some("64".into())).unwrap(), 64);
        for bad in ["0", "65", "-1", "many", ""] {
            assert!(Door::each(Some(bad.into())).is_err(), "{bad}");
        }
    }
}
