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

/// Limits for one address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Limits {
    /// Connections at the same time, for example of a family behind one router.
    pub connections: usize,
    /// Attempts to connect at once. Afterwards there is one more every second.
    pub attempts: u32,
}
impl Limits {
    /// Reads `KELP_CONNECTIONS_PER_ADDRESS` and `KELP_ATTEMPTS_PER_ADDRESS`. If only
    /// this machine is served, everybody has the same address, and there is no limit
    /// for it unless somebody asks for one.
    pub fn read(value: impl Fn(&str) -> Option<String>, local: bool) -> super::Result<Self> {
        let number = |name: &str, default: usize, most: usize| match value(name) {
            None => Ok(default),
            Some(text) => match text.parse() {
                Ok(n) if (1..=most).contains(&n) => Ok(n),
                _ => Err(format!("{name} must be 1 to {most}")),
            },
        };
        let default = if local { (LIMIT, 1_000) } else { (8, 20) };
        Ok(Self {
            connections: number("KELP_CONNECTIONS_PER_ADDRESS", default.0, LIMIT)?,
            attempts: number("KELP_ATTEMPTS_PER_ADDRESS", default.1, 1_000)? as u32,
        })
    }
}

pub(super) struct Door {
    shield: ShieldEngine,
    from: [Option<IpAddr>; LIMIT],
    limits: Limits,
    /// Connections of one address that have not logged in.
    waiting: usize,
    pub refused: u64,
}

impl Door {
    pub fn new(limits: Limits, local: bool) -> Self {
        // One attempt costs two.
        let strict = ShieldConfig {
            limiter_table_capacity: 4_096,
            per_ip_rps: 2,
            per_ip_burst: 2 * limits.attempts,
            per_subnet_rps: 20,
            per_subnet_burst: 200.max(2 * limits.attempts),
            pre_auth_global_rps: 100,
            ..ShieldConfig::default()
        };
        // Tests on one machine start many clients at once.
        let rates = if local && limits.attempts == 1_000 {
            ShieldConfig::default()
        } else {
            strict
        };
        Self {
            shield: ShieldEngine::new(rates, 0),
            from: [None; LIMIT],
            limits,
            waiting: if local { LIMIT } else { WAITING_EACH },
            refused: 0,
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
        let result = if count(&same) >= self.limits.connections {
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

    fn limits(connections: usize) -> Limits {
        Limits {
            connections,
            attempts: 20,
        }
    }
    fn ip(n: u32) -> IpAddr {
        Ipv4Addr::from(0x0a08_0000 + n).into()
    }

    #[test]
    fn one_address_cannot_take_every_place_but_a_family_can_play() {
        let mut door = Door::new(limits(8), false);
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
        let mut door = Door::new(limits(LIMIT), false);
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
        let mut door = Door::new(limits(8), false);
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
    fn a_router_that_restarts_brings_everybody_back() {
        // Eight players behind one address lose their connections together and return at
        // once, each trying twice. Nobody is locked out.
        let mut door = Door::new(limits(8), false);
        for slot in 0..8 {
            assert!(door.connect(slot, ip(1), |_| false, 0).is_ok());
        }
        for slot in 0..8 {
            door.leave(slot);
        }
        for slot in 0..8 {
            for _ in 0..2 {
                door.leave(slot);
                assert!(door.connect(slot, ip(1), |_| false, 60_000).is_ok());
            }
        }
        // Somebody who only fails is stopped, also for the others at this address, but
        // only for seconds and not for players who are in the game.
        let mut door = Door::new(limits(8), false);
        while door.connect(0, ip(1), |_| true, 0).is_ok() {
            door.failed(0, 0);
            door.leave(0);
        }
        assert!(door.connect(1, ip(1), |_| true, 0).is_err());
        assert!(door.connect(1, ip(2), |_| true, 0).is_ok());
        assert!(door.connect(2, ip(1), |_| true, 3_000).is_ok());
    }

    #[test]
    fn limits_are_validated_and_can_be_changed() {
        let read = |name: &'static str, text: &'static str, local| {
            Limits::read(move |n| (n == name).then(|| text.into()), local).ok()
        };
        let [each, tries] = ["KELP_CONNECTIONS_PER_ADDRESS", "KELP_ATTEMPTS_PER_ADDRESS"];
        assert_eq!(read("", "", false), Some(limits(8)));
        assert_eq!(read("", "", true).map(|l| l.connections), Some(LIMIT));
        assert_eq!(read(each, "64", false), Some(limits(64)));
        assert_eq!(read(tries, "5", false).map(|l| l.attempts), Some(5));
        for bad in ["0", "65", "-1", "many", ""] {
            assert_eq!(read(each, bad, false), None, "{bad}");
        }
        assert_eq!(read(tries, "1001", true), None);
        // Strict limits also work on one machine, for trying them out.
        let strict = Limits {
            connections: 8,
            attempts: 5,
        };
        let mut door = Door::new(strict, true);
        let tried = (0..9).take_while(|_| {
            door.leave(0);
            door.connect(0, ip(1), |_| false, 0).is_ok()
        });
        assert_eq!(tried.count(), 5);
    }
}
