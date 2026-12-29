//! Which network the server listens on. Without configuration only this machine.
//!
//! Stock clients speak plain UDP, so whoever is on the way can read a login ticket and
//! use it first. Expiry and single use do not prevent that. Other machines are therefore
//! only served through a WireGuard interface, which encrypts and authenticates both
//! sides below the game. There is no setting that allows anything less.
use super::Result;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Exposure {
    pub address: SocketAddrV4,
    /// The WireGuard interface, unless only this machine is served.
    pub tunnel: Option<String>,
}

impl Exposure {
    /// Reads `KELP_LISTEN`, `KELP_TUNNEL` and the older `KELP_QA_PORT`.
    pub fn read(value: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let (listen, tunnel) = (value("KELP_LISTEN"), value("KELP_TUNNEL"));
        let port = value("KELP_QA_PORT");
        let Some(listen) = listen else {
            if tunnel.is_some() {
                return Err("KELP_TUNNEL needs KELP_LISTEN".into());
            }
            let port = match port {
                Some(port) => port.parse().map_err(|_| "invalid KELP_QA_PORT")?,
                None => 0,
            };
            return Ok(Self {
                address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
                tunnel: None,
            });
        };
        if port.is_some() {
            return Err("use either KELP_LISTEN or KELP_QA_PORT".into());
        }
        let address = match listen.parse() {
            Ok(SocketAddr::V4(address)) => address,
            Ok(SocketAddr::V6(_)) => {
                return Err("KELP_LISTEN: the game protocol only knows IPv4".into())
            }
            Err(_) => return Err("KELP_LISTEN must look like 10.8.0.1:17091".into()),
        };
        let ip = *address.ip();
        if ip == Ipv4Addr::LOCALHOST && tunnel.is_none() {
            return Ok(Self {
                address,
                tunnel: None,
            });
        }
        if ip.is_unspecified()
            || ip.is_loopback()
            || ip.is_multicast()
            || ip.is_broadcast()
            || ip.is_link_local()
        {
            return Err("KELP_LISTEN must be the address of one interface".into());
        }
        if address.port() < 1024 {
            return Err("KELP_LISTEN needs a port from 1024 to 65535".into());
        }
        let Some(tunnel) = tunnel else {
            return Err(
                "logins are not encrypted, so other machines need a WireGuard interface. \
                 Name it in KELP_TUNNEL"
                    .into(),
            );
        };
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        if !(1..=15).contains(&tunnel.len()) || !tunnel.bytes().all(plain) {
            return Err("invalid KELP_TUNNEL".into());
        }
        Ok(Self {
            address,
            tunnel: Some(tunnel),
        })
    }

    /// Asks the kernel whether the interface is what the configuration says.
    pub fn verify(&self) -> Result<()> {
        let Some(name) = &self.tunnel else {
            return Ok(());
        };
        if !cfg!(target_os = "linux") {
            return Err("other machines are only served on Linux".into());
        }
        let about = std::fs::read_to_string(format!("/sys/class/net/{name}/uevent"))
            .map_err(|_| format!("there is no interface {name}"))?;
        if !is_wireguard(&about) {
            return Err(format!("{name} is not a WireGuard interface").into());
        }
        Ok(())
    }

    /// What the helper is started with. It checks that the address belongs to the
    /// interface and takes packets from nowhere else.
    pub fn arguments(&self) -> Vec<String> {
        let mut all = Vec::new();
        // Without a port the helper picks a free one.
        if self.address.port() != 0 {
            all.push(self.address.port().to_string());
        }
        if let Some(name) = &self.tunnel {
            all.extend([self.address.ip().to_string(), name.clone()]);
        }
        all
    }
}

fn is_wireguard(uevent: &str) -> bool {
    uevent.lines().any(|line| line == "DEVTYPE=wireguard")
}

/// IPv4 addresses inside IPv6 ones count as themselves.
pub(super) fn plain(address: IpAddr) -> IpAddr {
    address.to_canonical()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(all: &[(&str, &str)]) -> Result<Exposure> {
        Exposure::read(|name| {
            let found = all.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| (*value).into())
        })
    }

    #[test]
    fn nothing_but_this_machine_without_a_tunnel() -> Result<()> {
        let default = read(&[])?;
        assert_eq!(default.address, "127.0.0.1:0".parse()?);
        assert!(default.arguments().is_empty());
        default.verify()?;
        assert_eq!(read(&[("KELP_QA_PORT", "17091")])?.arguments(), ["17091"]);
        let local = read(&[("KELP_LISTEN", "127.0.0.1:17091")])?;
        assert_eq!((local.arguments().len(), local.tunnel), (1, None));
        for listen in [
            "203.0.113.5:17091",
            "10.8.0.1:17091",
            "0.0.0.0:17091",
            "[::1]:17091",
            "[::]:17091",
            "localhost:17091",
            "17091",
            "",
        ] {
            assert!(read(&[("KELP_LISTEN", listen)]).is_err(), "{listen}");
        }
        assert!(read(&[("KELP_QA_PORT", "70000")]).is_err());
        assert!(read(&[("KELP_TUNNEL", "wg0")]).is_err());
        let both = [("KELP_LISTEN", "127.0.0.1:1"), ("KELP_QA_PORT", "2")];
        assert!(read(&both).is_err());
        Ok(())
    }

    #[test]
    fn a_tunnel_is_checked_and_not_believed() -> Result<()> {
        let with = |listen, name| read(&[("KELP_LISTEN", listen), ("KELP_TUNNEL", name)]);
        let good = with("10.8.0.1:17091", "wg-kelp")?;
        assert_eq!(good.arguments(), ["17091", "10.8.0.1", "wg-kelp"]);
        for listen in [
            "0.0.0.0:17091",
            "127.0.0.1:17091",
            "224.0.0.1:17091",
            "255.255.255.255:17091",
            "169.254.1.1:17091",
            "10.8.0.1:0",
            "10.8.0.1:80",
        ] {
            assert!(with(listen, "wg0").is_err(), "{listen}");
        }
        for name in ["", "../eth0", "wg 0", "a-name-that-is-too-long"] {
            assert!(with("10.8.0.1:17091", name).is_err(), "{name}");
        }
        // There is no such interface, whatever the configuration says.
        assert!(with("10.8.0.1:17091", "kelp-none")?.verify().is_err());
        assert!(is_wireguard("DEVTYPE=wireguard\nINTERFACE=wg0\n"));
        assert!(!is_wireguard("INTERFACE=wireguard\nDEVTYPE=bridge\n"));
        Ok(())
    }
}
