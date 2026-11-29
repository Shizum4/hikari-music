//! Parse the listen addresses and admit peers before HTTP sees the stream.

use std::{
    collections::HashSet,
    io,
    net::{IpAddr, SocketAddr},
    sync::LazyLock,
};

use anyhow::{Context as _, Result, bail};
use axum::serve::Listener;
use ipnet::IpNet;
use tokio::net::{TcpListener, TcpStream};

const PORT: u16 = 8797;

#[derive(Debug, Clone, Copy)]
pub(super) enum Peer {
    Private,
    Exact(IpAddr),
}

impl Peer {
    fn accepts(self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        match self {
            Self::Private => is_private(ip),
            Self::Exact(expected) => ip == expected,
        }
    }
}

pub(super) struct Config {
    pub addresses: Vec<SocketAddr>,
    pub peer: Peer,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        fn read(key: &str) -> Result<Option<String>> {
            match std::env::var(key) {
                Ok(value) => Ok(Some(value)),
                Err(std::env::VarError::NotPresent) => Ok(None),
                Err(error) => Err(error).with_context(|| format!("cannot read {key}")),
            }
        }
        Self::parse(
            read("HIKARI_MUSIC_BIND")?.as_deref(),
            read("HIKARI_MUSIC_PEER")?.as_deref(),
        )
    }

    fn parse(bind: Option<&str>, peer: Option<&str>) -> Result<Self> {
        let bind = bind.unwrap_or_default().trim();
        if bind.is_empty() {
            return Ok(Self {
                addresses: Vec::new(),
                peer: Peer::Private,
            });
        }
        let peer = match peer.map(str::trim) {
            Some("private") => Peer::Private,
            Some(peer) => Peer::Exact(
                peer.parse::<IpAddr>()
                    .context("invalid HIKARI_MUSIC_PEER")?
                    .to_canonical(),
            ),
            None => bail!("HIKARI_MUSIC_PEER is required when listening"),
        };
        let mut unique = HashSet::new();
        let mut addresses = Vec::new();
        for part in bind.split(',') {
            let ip = part
                .trim()
                .parse::<IpAddr>()
                .context("invalid HIKARI_MUSIC_BIND address")?
                .to_canonical();
            if ip.is_unspecified() || ip.is_multicast() {
                bail!("HIKARI_MUSIC_BIND needs a specific unicast address");
            }
            if unique.insert(ip) {
                addresses.push(SocketAddr::new(ip, PORT));
            }
        }
        Ok(Self { addresses, peer })
    }
}

/// Reuse Axum's accept error backoff, then drop refused connections without responding.
pub(super) struct FilteredListener(pub TcpListener, pub Peer);

impl Listener for FilteredListener {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, addr) = Listener::accept(&mut self.0).await;
            if self.1.accepts(addr.ip()) {
                return (stream, addr);
            }
            drop(stream);
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

// Python ipaddress's non-global ranges, including the shared Tailscale/CGNAT block.
fn is_private(ip: IpAddr) -> bool {
    static RANGES: LazyLock<Vec<IpNet>> = LazyLock::new(|| {
        networks(&[
            "0.0.0.0/8",
            "10.0.0.0/8",
            "100.64.0.0/10",
            "127.0.0.0/8",
            "169.254.0.0/16",
            "172.16.0.0/12",
            "192.0.0.0/24",
            "192.0.2.0/24",
            "192.168.0.0/16",
            "198.18.0.0/15",
            "198.51.100.0/24",
            "203.0.113.0/24",
            "240.0.0.0/4",
            "::/128",
            "::1/128",
            "64:ff9b:1::/48",
            "100::/64",
            "2001::/23",
            "2001:db8::/32",
            "2002::/16",
            "3fff::/20",
            "fc00::/7",
            "fe80::/10",
        ])
    });
    static EXCEPTIONS: LazyLock<Vec<IpNet>> = LazyLock::new(|| {
        networks(&[
            "192.0.0.9/32",
            "192.0.0.10/32",
            "2001:1::1/128",
            "2001:1::2/128",
            "2001:3::/32",
            "2001:4:112::/48",
            "2001:20::/28",
            "2001:30::/28",
        ])
    });
    RANGES.iter().any(|net| net.contains(&ip)) && !EXCEPTIONS.iter().any(|net| net.contains(&ip))
}

fn networks(values: &[&str]) -> Vec<IpNet> {
    values
        .iter()
        .map(|value| value.parse().expect("constant network"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_config_requires_an_explicit_peer_and_specific_addresses() {
        assert!(Config::parse(Some(" "), None).unwrap().addresses.is_empty());
        let config = Config::parse(Some("127.0.0.1, ::1, 127.0.0.1"), Some("private")).unwrap();
        assert_eq!(
            config.addresses,
            [
                "127.0.0.1:8797".parse().unwrap(),
                "[::1]:8797".parse().unwrap()
            ]
        );
        for bind in ["0.0.0.0", "::", "224.0.0.1", "localhost", "127.0.0.1,"] {
            assert!(Config::parse(Some(bind), Some("private")).is_err());
        }
        assert!(Config::parse(Some("127.0.0.1"), None).is_err());
        assert!(Config::parse(Some("127.0.0.1"), Some("any")).is_err());
    }

    #[test]
    fn peer_filter_matches_private_networks_and_canonicalizes_mapped_addresses() {
        for address in [
            "127.0.0.1",
            "192.168.100.1",
            "100.64.0.1",
            "100.127.255.255",
            "::1",
            "fd7a:115c:a1e0::1",
            "::ffff:10.0.0.8",
        ] {
            assert!(Peer::Private.accepts(address.parse().unwrap()), "{address}");
        }
        for address in [
            "1.1.1.1",
            "100.128.0.0",
            "192.0.0.9",
            "2606:4700::1111",
            "2001:3::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(
                !Peer::Private.accepts(address.parse().unwrap()),
                "{address}"
            );
        }
        let peer = Config::parse(Some("127.0.0.1"), Some("::ffff:127.0.0.1"))
            .unwrap()
            .peer;
        assert!(peer.accepts("127.0.0.1".parse().unwrap()));
        assert!(!peer.accepts("127.0.0.2".parse().unwrap()));
    }
}
