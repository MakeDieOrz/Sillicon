//! `quinn` QUIC TLS 1.3 server & client endpoints + priority-tracked control session.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::sync::mpsc;

use crate::{
    BusError, ControlMessage, PriorityClass, RAW_AUDIO_MAGIC, RAW_AUDIO_STREAM_MAGIC,
    RAW_VIDEO_MAGIC, RAW_VIDEO_STREAM_MAGIC, RawAudioFrame, RawVideoFrame, SILLICON_BUS_ALPN,
    WIRE_HEADER_LEN, WIRE_MAGIC, WireHeader,
};

/// Live per-priority packet & byte telemetry exposed to the Console UI monitor window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BusTelemetrySnapshot {
    pub p0_packets: u64,
    pub p1_packets: u64,
    pub p2_packets: u64,
    pub p3_packets: u64,
    pub total_bytes_tx: u64,
    pub total_bytes_rx: u64,
    pub datagrams_tx: u64,
}

#[derive(Debug, Default)]
pub struct BusTelemetryCounters {
    pub p0_packets: AtomicU64,
    pub p1_packets: AtomicU64,
    pub p2_packets: AtomicU64,
    pub p3_packets: AtomicU64,
    pub total_bytes_tx: AtomicU64,
    pub total_bytes_rx: AtomicU64,
    pub datagrams_tx: AtomicU64,
}

impl BusTelemetryCounters {
    pub fn record_tx(&self, prio: PriorityClass, bytes: usize, is_datagram: bool) {
        self.record_prio(prio);
        self.total_bytes_tx
            .fetch_add(bytes as u64, Ordering::Relaxed);
        if is_datagram {
            self.datagrams_tx.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_rx(&self, prio: PriorityClass, bytes: usize) {
        self.record_prio(prio);
        self.total_bytes_rx
            .fetch_add(bytes as u64, Ordering::Relaxed);
    }

    fn record_prio(&self, prio: PriorityClass) {
        match prio {
            PriorityClass::P0RealtimeInput => self.p0_packets.fetch_add(1, Ordering::Relaxed),
            PriorityClass::P1WindowState => self.p1_packets.fetch_add(1, Ordering::Relaxed),
            PriorityClass::P2SystemBridge => self.p2_packets.fetch_add(1, Ordering::Relaxed),
            PriorityClass::P3BulkBackground => self.p3_packets.fetch_add(1, Ordering::Relaxed),
        };
    }

    pub fn snapshot(&self) -> BusTelemetrySnapshot {
        BusTelemetrySnapshot {
            p0_packets: self.p0_packets.load(Ordering::Relaxed),
            p1_packets: self.p1_packets.load(Ordering::Relaxed),
            p2_packets: self.p2_packets.load(Ordering::Relaxed),
            p3_packets: self.p3_packets.load(Ordering::Relaxed),
            total_bytes_tx: self.total_bytes_tx.load(Ordering::Relaxed),
            total_bytes_rx: self.total_bytes_rx.load(Ordering::Relaxed),
            datagrams_tx: self.datagrams_tx.load(Ordering::Relaxed),
        }
    }
}

/// Closes a `quinn::Endpoint` when dropped so host restarts cleanly free the bound UDP port.
#[derive(Debug)]
pub struct CloseEndpointOnDrop(pub quinn::Endpoint);

impl Drop for CloseEndpointOnDrop {
    fn drop(&mut self) {
        self.0.close(0u32.into(), b"host stopped");
    }
}

/// Closes all dual-stack `quinn::Endpoint`s when dropped.
#[derive(Debug)]
pub struct CloseEndpointsOnDrop(pub Vec<quinn::Endpoint>);

impl Drop for CloseEndpointsOnDrop {
    fn drop(&mut self) {
        for ep in &self.0 {
            ep.close(0u32.into(), b"host stopped");
        }
    }
}

/// Conservative QUIC transport tuning safe across Tailscale (1280 MTU), Surge Snell, and TUN drivers.
fn build_tunnel_safe_transport_config() -> quinn::TransportConfig {
    let mut transport = quinn::TransportConfig::default();
    transport.datagram_receive_buffer_size(Some(256 * 1024));
    // Avoid DF PMTUD blackholes and UDP GSO drops over Surge VIF / WireGuard / Tailscale tunnels.
    transport.initial_mtu(1200);
    transport.min_mtu(1200);
    transport.mtu_discovery_config(None);
    transport.enable_segmentation_offload(false);
    transport.keep_alive_interval(Some(std::time::Duration::from_secs(4)));
    if let Ok(idle) = std::time::Duration::from_secs(20).try_into() {
        transport.max_idle_timeout(Some(idle));
    }
    transport
}

fn bind_udp_socket(bind_addr: SocketAddr) -> std::io::Result<std::net::UdpSocket> {
    match bind_addr {
        SocketAddr::V4(_) => {
            let sock = std::net::UdpSocket::bind(bind_addr)?;
            sock.set_nonblocking(true)?;
            Ok(sock)
        }
        SocketAddr::V6(_) => {
            let sock = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
            sock.set_only_v6(true)?;
            sock.set_nonblocking(true)?;
            sock.bind(&bind_addr.into())?;
            Ok(std::net::UdpSocket::from(sock))
        }
    }
}

/// Uses `aws-lc-rs` with hybrid post-quantum `X25519MLKEM768` prioritized first and
/// `TLS_AES_256_GCM_SHA384` preferred for 256-bit post-quantum symmetric security.
fn pq_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    let mut provider = rustls::crypto::aws_lc_rs::default_provider();
    provider.kx_groups = vec![
        rustls::crypto::aws_lc_rs::kx_group::X25519MLKEM768,
        rustls::crypto::aws_lc_rs::kx_group::X25519,
    ];
    provider.cipher_suites = vec![
        rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_256_GCM_SHA384,
        rustls::crypto::aws_lc_rs::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
        rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256,
    ];
    Arc::new(provider)
}

fn build_server_config() -> Result<(quinn::ServerConfig, Vec<u8>), BusError> {
    let cert = rcgen::generate_simple_self_signed(vec!["sillicon.local".into(), "localhost".into()])
        .map_err(|_| BusError::TlsConfig("rcgen cert generation failed"))?;
    let cert_der: CertificateDer<'static> = cert.cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));

    let mut tls = rustls::ServerConfig::builder_with_provider(pq_crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| BusError::TlsConfig("tls versions"))?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der.clone()], key_der)
        .map_err(|_| BusError::TlsConfig("single cert"))?;
    tls.alpn_protocols = vec![SILLICON_BUS_ALPN.to_vec()];

    let mut server_cfg = quinn::ServerConfig::with_crypto(Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(tls)
            .map_err(|_| BusError::TlsConfig("quic server config"))?,
    ));
    server_cfg.transport_config(Arc::new(build_tunnel_safe_transport_config()));
    Ok((server_cfg, cert_der.as_ref().to_vec()))
}

/// Ephemeral self-signed server cert + ALPN (`sillicon-bus/v1`) for local/LAN/VPN QUIC sessions.
/// Session authentication is already mutually proven inside `SPEC-001` TCP 5900 handshake.
pub fn build_server_endpoint(bind_addr: SocketAddr) -> Result<(quinn::Endpoint, Vec<u8>), BusError> {
    let (server_cfg, cert_der) = build_server_config()?;
    let runtime =
        quinn::default_runtime().ok_or_else(|| BusError::TlsConfig("no async runtime"))?;
    let sock = bind_udp_socket(bind_addr)?;
    let endpoint =
        quinn::Endpoint::new(quinn::EndpointConfig::default(), Some(server_cfg), sock, runtime)?;
    Ok((endpoint, cert_der))
}

/// Binds an IPv4 QUIC server endpoint on `port` plus a best-effort IPv6-only endpoint on the same port.
pub fn build_dual_stack_server_endpoints(
    port: u16,
) -> Result<(Vec<quinn::Endpoint>, Vec<u8>), BusError> {
    let (server_cfg, cert_der) = build_server_config()?;
    let runtime =
        quinn::default_runtime().ok_or_else(|| BusError::TlsConfig("no async runtime"))?;

    let v4_sock = bind_udp_socket(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port))?;
    let v4_ep = quinn::Endpoint::new(
        quinn::EndpointConfig::default(),
        Some(server_cfg.clone()),
        v4_sock,
        runtime.clone(),
    )?;
    let actual_port = v4_ep.local_addr().map(|a| a.port()).unwrap_or(port);
    let mut endpoints = vec![v4_ep];

    if let Ok(v6_sock) = bind_udp_socket(SocketAddr::new(
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        actual_port,
    )) && let Ok(v6_ep) = quinn::Endpoint::new(
        quinn::EndpointConfig::default(),
        Some(server_cfg),
        v6_sock,
        runtime,
    ) {
        endpoints.push(v6_ep);
    }

    Ok((endpoints, cert_der))
}

#[derive(Debug)]
struct PinnedOrEphemeralCertVerifier {
    expected_cert_der: Option<Vec<u8>>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedOrEphemeralCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if let Some(expected) = &self.expected_cert_der
            && end_entity.as_ref() != expected.as_slice()
        {
            return Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::BadSignature,
            ));
        }
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            rustls::SignatureScheme::ED25519,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA384,
        ]
    }
}

pub async fn connect_client_bus(
    server_addr: SocketAddr,
    pinned_cert_der: Option<Vec<u8>>,
) -> Result<(quinn::Endpoint, quinn::Connection), BusError> {
    let server_addr = if let IpAddr::V6(v6) = server_addr.ip()
        && let Some(v4) = v6.to_ipv4_mapped()
    {
        SocketAddr::new(IpAddr::V4(v4), server_addr.port())
    } else {
        server_addr
    };

    let mut tls = rustls::ClientConfig::builder_with_provider(pq_crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| BusError::TlsConfig("client tls versions"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedOrEphemeralCertVerifier {
            expected_cert_der: pinned_cert_der,
        }))
        .with_no_client_auth();
    tls.alpn_protocols = vec![SILLICON_BUS_ALPN.to_vec()];

    let mut client_cfg = quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(tls)
            .map_err(|_| BusError::TlsConfig("quic client config"))?,
    ));
    client_cfg.transport_config(Arc::new(build_tunnel_safe_transport_config()));

    let bind_addr = match server_addr {
        SocketAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        SocketAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
    };
    let runtime =
        quinn::default_runtime().ok_or_else(|| BusError::TlsConfig("no async runtime"))?;
    let sock = bind_udp_socket(bind_addr)?;
    let mut endpoint = quinn::Endpoint::new(quinn::EndpointConfig::default(), None, sock, runtime)?;
    endpoint.set_default_client_config(client_cfg);

    let conn = endpoint
        .connect(server_addr, "sillicon.local")
        .map_err(|_| BusError::TlsConfig("connect error"))?
        .await?;
    Ok((endpoint, conn))
}

/// Decodes a single framed `ControlMessage` from an arbitrary byte slice.
pub fn decode_control_frame(frame: &[u8]) -> Result<ControlMessage, BusError> {
    let hdr = WireHeader::decode(frame)?;
    let expected_end = WIRE_HEADER_LEN + hdr.payload_len as usize;
    if frame.len() < expected_end {
        return Err(BusError::IncompleteHeader(frame.len()));
    }
    let msg: ControlMessage = serde_json::from_slice(&frame[WIRE_HEADER_LEN..expected_end])?;
    Ok(msg)
}

/// Spawns background loops draining incoming QUIC datagrams & uni-streams into `tx`.
pub fn spawn_incoming_dispatch(
    conn: quinn::Connection,
    telemetry: Arc<BusTelemetryCounters>,
) -> mpsc::Receiver<ControlMessage> {
    spawn_dispatch_inner(conn, telemetry, None, None)
}

/// Spawns background loops draining both `ControlMessage` frames and `RawVideoFrame` Annex-B streams.
pub fn spawn_incoming_dispatch_with_video(
    conn: quinn::Connection,
    telemetry: Arc<BusTelemetryCounters>,
) -> (mpsc::Receiver<ControlMessage>, mpsc::Receiver<RawVideoFrame>) {
    let (v_tx, v_rx) = mpsc::channel(128);
    let ctrl_rx = spawn_dispatch_inner(conn, telemetry, Some(v_tx), None);
    (ctrl_rx, v_rx)
}

/// Spawns background loops draining `ControlMessage`, `RawVideoFrame`, and `RawAudioFrame` streams.
pub fn spawn_incoming_dispatch_with_media(
    conn: quinn::Connection,
    telemetry: Arc<BusTelemetryCounters>,
) -> (
    mpsc::Receiver<ControlMessage>,
    mpsc::Receiver<RawVideoFrame>,
    mpsc::Receiver<RawAudioFrame>,
) {
    let (v_tx, v_rx) = mpsc::channel(128);
    let (a_tx, a_rx) = mpsc::channel(256);
    let ctrl_rx = spawn_dispatch_inner(conn, telemetry, Some(v_tx), Some(a_tx));
    (ctrl_rx, v_rx, a_rx)
}

fn spawn_dispatch_inner(
    conn: quinn::Connection,
    telemetry: Arc<BusTelemetryCounters>,
    video_tx: Option<mpsc::Sender<RawVideoFrame>>,
    audio_tx: Option<mpsc::Sender<RawAudioFrame>>,
) -> mpsc::Receiver<ControlMessage> {
    let (tx, rx) = mpsc::channel(256);

    // Datagram loop (P0 low-latency pointer fast path)
    let dg_conn = conn.clone();
    let dg_tx = tx.clone();
    let dg_tel = telemetry.clone();
    tokio::spawn(async move {
        while let Ok(bytes) = dg_conn.read_datagram().await {
            if let Ok(msg) = decode_control_frame(&bytes) {
                dg_tel.record_rx(msg.priority(), bytes.len());
                if dg_tx.send(msg).await.is_err() {
                    break;
                }
            }
        }
    });

    // Unidirectional weighted stream loop (P0..P3 control + persistent ordered streams + RawVideoFrame streams)
    tokio::spawn(async move {
        while let Ok(mut recv) = conn.accept_uni().await {
            let st_tx = tx.clone();
            let st_vtx = video_tx.clone();
            let st_atx = audio_tx.clone();
            let st_tel = telemetry.clone();
            tokio::spawn(async move {
                let mut first = [0u8; 1];
                if recv.read_exact(&mut first).await.is_err() {
                    return;
                }
                match first[0] {
                    WIRE_MAGIC => {
                        let mut first_iter = true;
                        loop {
                            let mut hdr_buf = [0u8; WIRE_HEADER_LEN];
                            if first_iter {
                                hdr_buf[0] = WIRE_MAGIC;
                                if recv.read_exact(&mut hdr_buf[1..]).await.is_err() {
                                    break;
                                }
                                first_iter = false;
                            } else if recv.read_exact(&mut hdr_buf).await.is_err() {
                                break;
                            }
                            let Ok(hdr) = WireHeader::decode(&hdr_buf) else {
                                break;
                            };
                            let plen = hdr.payload_len as usize;
                            if plen > 16 * 1024 * 1024 {
                                break;
                            }
                            let mut payload = vec![0u8; plen];
                            if recv.read_exact(&mut payload).await.is_err() {
                                break;
                            }
                            if let Ok(msg) = serde_json::from_slice::<ControlMessage>(&payload) {
                                st_tel.record_rx(msg.priority(), WIRE_HEADER_LEN + plen);
                                if st_tx.send(msg).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    RAW_VIDEO_STREAM_MAGIC => {
                        let Some(vtx) = st_vtx else {
                            return;
                        };
                        loop {
                            let mut len_buf = [0u8; 4];
                            if recv.read_exact(&mut len_buf).await.is_err() {
                                break;
                            }
                            let frame_len = u32::from_be_bytes(len_buf) as usize;
                            if frame_len == 0 || frame_len > 16 * 1024 * 1024 {
                                break;
                            }
                            let mut payload = vec![0u8; frame_len];
                            if recv.read_exact(&mut payload).await.is_err() {
                                break;
                            }
                            if let Ok(frame) = RawVideoFrame::decode(Bytes::from(payload)) {
                                st_tel.record_rx(PriorityClass::P1WindowState, frame_len);
                                if vtx.send(frame).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    RAW_VIDEO_MAGIC => {
                        if let Ok(rest) = recv.read_to_end(16 * 1024 * 1024).await {
                            let mut full = Vec::with_capacity(1 + rest.len());
                            full.push(first[0]);
                            full.extend_from_slice(&rest);
                            let full_len = full.len();
                            if let Some(vtx) = st_vtx
                                && let Ok(frame) = RawVideoFrame::decode(Bytes::from(full))
                            {
                                st_tel.record_rx(PriorityClass::P1WindowState, full_len);
                                let _ = vtx.send(frame).await;
                            }
                        }
                    }
                    RAW_AUDIO_STREAM_MAGIC => {
                        let Some(atx) = st_atx else {
                            return;
                        };
                        loop {
                            let mut len_buf = [0u8; 4];
                            if recv.read_exact(&mut len_buf).await.is_err() {
                                break;
                            }
                            let frame_len = u32::from_be_bytes(len_buf) as usize;
                            if frame_len == 0 || frame_len > 2 * 1024 * 1024 {
                                break;
                            }
                            let mut payload = vec![0u8; frame_len];
                            if recv.read_exact(&mut payload).await.is_err() {
                                break;
                            }
                            if let Ok(frame) = RawAudioFrame::decode(Bytes::from(payload)) {
                                st_tel.record_rx(PriorityClass::P1WindowState, frame_len);
                                if atx.send(frame).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    RAW_AUDIO_MAGIC => {
                        if let Ok(rest) = recv.read_to_end(2 * 1024 * 1024).await {
                            let mut full = Vec::with_capacity(1 + rest.len());
                            full.push(first[0]);
                            full.extend_from_slice(&rest);
                            let full_len = full.len();
                            if let Some(atx) = st_atx
                                && let Ok(frame) = RawAudioFrame::decode(Bytes::from(full))
                            {
                                st_tel.record_rx(PriorityClass::P1WindowState, full_len);
                                let _ = atx.send(frame).await;
                            }
                        }
                    }
                    _ => {}
                }
            });
        }
    });

    rx
}
