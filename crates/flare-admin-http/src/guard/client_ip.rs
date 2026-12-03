//! One proxy-trust policy for audit, captcha and public endpoint throttling.
//! Trust connection peers, never a caller's assertion that it is a proxy.
use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderMap, request::Parts},
};
use ipnet::IpNet;

use crate::host::AdminHost;

#[derive(Clone, Debug, Default)]
pub struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    /// Empty/missing configuration trusts no proxies. No DNS or wildcard trust.
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        if raw.trim().is_empty() {
            return Ok(Self::default());
        }
        let mut networks = Vec::new();
        for value in raw.split(',') {
            let value = value.trim();
            let network = match value.parse::<IpNet>() {
                Ok(network) => network.trunc(),
                Err(_) => value
                    .parse::<IpAddr>()
                    .map(|ip| IpNet::from(ip.to_canonical()))
                    .map_err(|_| {
                        anyhow::anyhow!("TRUSTED_PROXIES requires comma-separated IPs/CIDRs")
                    })?,
            };
            anyhow::ensure!(
                network.prefix_len() > 0,
                "TRUSTED_PROXIES cannot trust all addresses"
            );
            networks.push(network);
            anyhow::ensure!(
                networks.len() <= 32,
                "TRUSTED_PROXIES allows at most 32 entries"
            );
        }
        Ok(Self(networks))
    }

    fn contains(&self, ip: IpAddr) -> bool {
        self.0
            .iter()
            .any(|network| network.contains(&ip.to_canonical()))
    }

    pub fn client_ip(&self, headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<IpAddr> {
        let peer = peer?.ip().to_canonical();
        if !self.contains(peer) {
            return Some(peer);
        }
        let mut fields = headers.get_all("x-forwarded-for").iter();
        let Some(value) = fields.next().and_then(|value| value.to_str().ok()) else {
            return Some(peer);
        };
        // Ambiguous, malformed or oversized chains fail closed to the observed
        // peer. X-Real-IP/Forwarded are deliberately not alternate authorities.
        if fields.next().is_some() || value.len() > 1024 {
            return Some(peer);
        }
        let mut chain = Vec::new();
        for value in value.split(',') {
            let Ok(ip) = value.trim().parse::<IpAddr>() else {
                return Some(peer);
            };
            chain.push(ip.to_canonical());
            if chain.len() > 16 {
                return Some(peer);
            }
        }
        let mut current = peer;
        // Walk from the socket toward the client. Stop at the first untrusted
        // hop; a client-controlled leftmost prefix cannot override that hop.
        for ip in chain.into_iter().rev() {
            if !self.contains(current) {
                break;
            }
            current = ip;
        }
        Some(current)
    }
}

/// The client address under the host's proxy policy (empty without a connection peer).
pub struct ClientIp(pub String);

impl<S: AdminHost> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|v| v.0);
        Ok(Self(
            state
                .trusted_proxies()
                .client_ip(&parts.headers, peer)
                .map(|ip| ip.to_string())
                .unwrap_or_default(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", value.parse().unwrap());
        headers
    }

    fn peer(value: &str) -> Option<SocketAddr> {
        Some(value.parse().unwrap())
    }

    fn ip(value: &str) -> Option<IpAddr> {
        Some(value.parse().unwrap())
    }

    #[test]
    fn configuration_is_explicit_bounded_and_fail_closed() {
        assert!(TrustedProxies::parse("").unwrap().0.is_empty());
        assert!(TrustedProxies::parse(" 127.0.0.1, 10.0.0.0/24, ::1 ").is_ok());
        for raw in [
            "*",
            "0.0.0.0/0",
            "::/0",
            "localhost",
            "127.0.0.1:80",
            "127.0.0.1,",
            "typo",
        ] {
            assert!(TrustedProxies::parse(raw).is_err(), "{raw}");
        }
        assert!(TrustedProxies::parse(&vec!["127.0.0.1"; 33].join(",")).is_err());
    }

    #[test]
    fn untrusted_peer_and_default_ignore_forged_headers() {
        let h = headers("203.0.113.20");
        for policy in [
            TrustedProxies::default(),
            TrustedProxies::parse("10.0.0.0/24").unwrap(),
        ] {
            assert_eq!(
                policy.client_ip(&h, peer("192.0.2.1:1234")),
                ip("192.0.2.1")
            );
        }
    }

    #[test]
    fn right_to_left_stops_at_untrusted_hop_not_forged_prefix() {
        let policy = TrustedProxies::parse("127.0.0.1,10.0.0.0/24").unwrap();
        assert_eq!(
            policy.client_ip(
                &headers("198.51.100.66, 203.0.113.20, 10.0.0.5"),
                peer("127.0.0.1:1234")
            ),
            ip("203.0.113.20")
        );
        assert_eq!(
            policy.client_ip(&headers("203.0.113.20"), peer("127.0.0.1:1234")),
            ip("203.0.113.20")
        );
    }

    #[test]
    fn malformed_duplicate_and_oversized_chains_fall_back_to_peer() {
        let policy = TrustedProxies::parse("127.0.0.1").unwrap();
        for value in [
            "",
            "unknown",
            "203.0.113.20,garbage",
            "203.0.113.20:80",
            "\"203.0.113.20\"",
            ",203.0.113.20",
        ] {
            assert_eq!(
                policy.client_ip(&headers(value), peer("127.0.0.1:1")),
                ip("127.0.0.1")
            );
        }
        for value in [vec!["10.0.0.1"; 17].join(","), " ".repeat(1025)] {
            assert_eq!(
                policy.client_ip(&headers(&value), peer("127.0.0.1:1")),
                ip("127.0.0.1")
            );
        }
        let mut h = headers("203.0.113.20");
        h.append("x-forwarded-for", "198.51.100.66".parse().unwrap());
        assert_eq!(policy.client_ip(&h, peer("127.0.0.1:1")), ip("127.0.0.1"));
    }

    #[test]
    fn ipv6_and_ipv4_mapped_peers_use_the_same_policy() {
        let policy = TrustedProxies::parse("127.0.0.1,::1,2001:db8:1::/64").unwrap();
        assert_eq!(
            policy.client_ip(&headers("203.0.113.20"), peer("[::ffff:127.0.0.1]:1")),
            ip("203.0.113.20")
        );
        assert_eq!(
            policy.client_ip(&headers("2001:db8:2::20,2001:db8:1::5"), peer("[::1]:1")),
            ip("2001:db8:2::20")
        );
    }

    #[test]
    fn no_peer_or_only_alternate_headers_cannot_create_trust() {
        let policy = TrustedProxies::parse("127.0.0.1").unwrap();
        assert_eq!(policy.client_ip(&headers("203.0.113.20"), None), None);
        let mut h = HeaderMap::new();
        h.insert("x-real-ip", "203.0.113.20".parse().unwrap());
        h.insert("forwarded", "for=203.0.113.20".parse().unwrap());
        assert_eq!(policy.client_ip(&h, peer("127.0.0.1:1")), ip("127.0.0.1"));
    }
}
