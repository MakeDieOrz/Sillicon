// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
//! Clean-room LAN auto-discovery beacons and 6-digit pairing code helpers.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::{HostTrack, ProtoError};

pub const DEFAULT_DISCOVERY_UDP_PORT: u16 = 5953;
pub const DISCOVERY_MULTICAST_V4: &str = "239.255.77.83";
pub const BEACON_MAGIC_V1: &str = "SILLICON-BEACON-V1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostDiscoveryBeacon {
    pub magic: String,
    pub host_id: String,
    pub host_name: String,
    pub arch: String,
    pub host_track: HostTrack,
    pub tcp_port: u16,
    pub quic_port: u16,
    pub requires_pairing: bool,
    pub nonce_ts_ms: u64,
}

impl HostDiscoveryBeacon {
    pub fn new(
        host_id: impl Into<String>,
        host_name: impl Into<String>,
        arch: impl Into<String>,
        host_track: HostTrack,
        tcp_port: u16,
        quic_port: u16,
        requires_pairing: bool,
    ) -> Self {
        Self {
            magic: BEACON_MAGIC_V1.to_owned(),
            host_id: host_id.into(),
            host_name: host_name.into(),
            arch: arch.into(),
            host_track,
            tcp_port,
            quic_port,
            requires_pairing,
            nonce_ts_ms: unix_now_ms(),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let parsed: Self = serde_json::from_slice(bytes)?;
        if parsed.magic != BEACON_MAGIC_V1 {
            return Err(ProtoError::UnsupportedGreeting(parsed.magic));
        }
        Ok(parsed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredHost {
    pub beacon: HostDiscoveryBeacon,
    pub source_ip: IpAddr,
    pub seen_at_ms: u64,
}

/// Generates a 6-digit pairing code formatted as `XXX-XXX` using CSPRNG.
pub fn generate_pairing_code() -> String {
    let rng = SystemRandom::new();
    let mut raw = [0u8; 4];
    if rng.fill(&mut raw).is_ok() {
        let num = u32::from_be_bytes(raw) % 1_000_000;
        let hi = num / 1_000;
        let lo = num % 1_000;
        format!("{hi:03}-{lo:03}")
    } else {
        let fallback = (unix_now_ms() % 900_000) + 100_000;
        let hi = fallback / 1_000;
        let lo = fallback % 1_000;
        format!("{hi:03}-{lo:03}")
    }
}

/// Normalizes user-entered pairing codes (`"123-456"`, `"123 456"`, `"123456"`) to ASCII digits.
pub fn normalize_pairing_code(raw: &str) -> String {
    raw.chars().filter(|ch| ch.is_ascii_digit()).collect()
}

pub fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Spawns a background UDP advertiser sending `HostDiscoveryBeacon` packets every `interval`.
pub fn spawn_beacon_advertiser(
    beacon: HostDiscoveryBeacon,
    discovery_port: u16,
    interval: Duration,
) -> JoinHandle<()> {
    spawn_beacon_advertiser_with_targets(
        beacon,
        vec![
            SocketAddr::new(
                IpAddr::V4(
                    DISCOVERY_MULTICAST_V4
                        .parse::<Ipv4Addr>()
                        .unwrap_or(Ipv4Addr::new(239, 255, 77, 83)),
                ),
                discovery_port,
            ),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), discovery_port),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), discovery_port),
        ],
        interval,
    )
}

/// Spawns a UDP advertiser targeting explicit destination socket addresses.
pub fn spawn_beacon_advertiser_with_targets(
    mut beacon: HostDiscoveryBeacon,
    targets: Vec<SocketAddr>,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(sock) = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).await
        else {
            return;
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_multicast_ttl_v4(2);
        let _ = sock.set_multicast_loop_v4(true);
        let mut ticker = tokio::time::interval(interval.max(Duration::from_millis(200)));
        loop {
            ticker.tick().await;
            beacon.nonce_ts_ms = unix_now_ms();
            if let Ok(payload) = beacon.encode() {
                for target in &targets {
                    let _ = sock.send_to(&payload, target).await;
                }
            }
        }
    })
}

/// Spawns a background UDP listener on `0.0.0.0:<discovery_port>` (joining multicast `239.255.77.83`)
/// and forwards valid discovered hosts to the returned channel.
pub async fn spawn_beacon_listener(
    discovery_port: u16,
) -> Result<(SocketAddr, mpsc::Receiver<DiscoveredHost>, JoinHandle<()>), ProtoError> {
    spawn_beacon_listener_on(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        discovery_port,
    ))
    .await
}

pub async fn spawn_beacon_listener_on(
    bind_addr: SocketAddr,
) -> Result<(SocketAddr, mpsc::Receiver<DiscoveredHost>, JoinHandle<()>), ProtoError> {
    let sock = UdpSocket::bind(bind_addr).await?;
    let local_addr = sock.local_addr()?;
    if let Ok(mcast) = DISCOVERY_MULTICAST_V4.parse::<Ipv4Addr>() {
        let _ = sock.join_multicast_v4(mcast, Ipv4Addr::UNSPECIFIED);
    }
    let sock = Arc::new(sock);
    let (tx, rx) = mpsc::channel(64);
    let handle = tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        loop {
            let Ok((len, peer)) = sock.recv_from(&mut buf).await else {
                break;
            };
            if let Ok(beacon) = HostDiscoveryBeacon::decode(&buf[..len]) {
                let discovered = DiscoveredHost {
                    beacon,
                    source_ip: peer.ip(),
                    seen_at_ms: unix_now_ms(),
                };
                if tx.send(discovered).await.is_err() {
                    break;
                }
            }
        }
    });
    Ok((local_addr, rx, handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_format_and_normalization() {
        let code = generate_pairing_code();
        assert_eq!(code.len(), 7);
        assert_eq!(code.as_bytes()[3], b'-');
        let digits = normalize_pairing_code(&code);
        assert_eq!(digits.len(), 6);
        assert!(digits.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(normalize_pairing_code(" 123-456 "), "123456");
        assert_eq!(normalize_pairing_code("908 112"), "908112");
    }

    #[test]
    fn beacon_roundtrip_and_magic_check() {
        let beacon = HostDiscoveryBeacon::new(
            "mac-studio-01",
            "Studio M2",
            "arm64",
            HostTrack::AppleSiliconNative,
            5950,
            5951,
            true,
        );
        let bytes = beacon.encode().expect("encode beacon");
        let decoded = HostDiscoveryBeacon::decode(&bytes).expect("decode beacon");
        assert_eq!(decoded, beacon);

        let mut bad = beacon.clone();
        bad.magic = "OTHER-PROTO".into();
        let bad_bytes = serde_json::to_vec(&bad).unwrap();
        assert!(HostDiscoveryBeacon::decode(&bad_bytes).is_err());
    }

    #[tokio::test]
    async fn beacon_loopback_advertiser_and_listener() {
        let (addr, mut rx, listener) =
            spawn_beacon_listener_on(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .await
                .expect("bind listener");
        let beacon = HostDiscoveryBeacon::new(
            "host-loopback",
            "MacBook Pro",
            "arm64",
            HostTrack::AppleSiliconNative,
            5950,
            5951,
            true,
        );
        let advertiser = spawn_beacon_advertiser_with_targets(
            beacon.clone(),
            vec![addr],
            Duration::from_millis(50),
        );

        let discovered = tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("beacon timeout")
            .expect("beacon item");
        assert_eq!(discovered.beacon.host_id, "host-loopback");
        assert_eq!(discovered.beacon.tcp_port, 5950);
        assert_eq!(discovered.beacon.quic_port, 5951);

        advertiser.abort();
        listener.abort();
    }
}
