//! `quinn` QUIC TLS 1.3 server & client endpoints + priority-tracked control session.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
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

/// Uses `ring` intentionally so macOS Universal, Windows MSVC, and MinGW cross-builds
/// require zero CMake/NASM native crypto toolchains.
#[allow(deprecated)]
fn ring_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Ephemeral self-signed server cert + ALPN (`sillicon-bus/v1`) for local/LAN QUIC sessions.
/// Session authentication is already mutually proven inside `SPEC-001` TCP 5900 handshake.
pub fn build_server_endpoint(bind_addr: SocketAddr) -> Result<(quinn::Endpoint, Vec<u8>), BusError> {
    let cert = rcgen::generate_simple_self_signed(vec!["sillicon.local".into(), "localhost".into()])
        .map_err(|_| BusError::TlsConfig("rcgen cert generation failed"))?;
    let cert_der: CertificateDer<'static> = cert.cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));

    let mut tls = rustls::ServerConfig::builder_with_provider(ring_crypto_provider())
    .with_safe_default_protocol_versions()
    .map_err(|_| BusError::TlsConfig("tls versions"))?
    .with_no_client_auth()
    .with_single_cert(vec![cert_der.clone()], key_der)
    .map_err(|_| BusError::TlsConfig("single cert"))?;
    tls.alpn_protocols = vec![SILLICON_BUS_ALPN.to_vec()];

    let mut transport = quinn::TransportConfig::default();
    transport.datagram_receive_buffer_size(Some(256 * 1024));
    transport.keep_alive_interval(Some(std::time::Duration::from_secs(2)));
    if let Ok(idle) = std::time::Duration::from_secs(6).try_into() {
        transport.max_idle_timeout(Some(idle));
    }
    let mut server_cfg = quinn::ServerConfig::with_crypto(Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(tls)
            .map_err(|_| BusError::TlsConfig("quic server config"))?,
    ));
    server_cfg.transport_config(Arc::new(transport));

    let endpoint = quinn::Endpoint::server(server_cfg, bind_addr)?;
    Ok((endpoint, cert_der.as_ref().to_vec()))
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
            rustls::SignatureScheme::ED25519,
            rustls::SignatureScheme::RSA_PSS_SHA256,
        ]
    }
}

pub async fn connect_client_bus(
    server_addr: SocketAddr,
    pinned_cert_der: Option<Vec<u8>>,
) -> Result<(quinn::Endpoint, quinn::Connection), BusError> {
    let mut tls = rustls::ClientConfig::builder_with_provider(ring_crypto_provider())
    .with_safe_default_protocol_versions()
    .map_err(|_| BusError::TlsConfig("client tls versions"))?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(PinnedOrEphemeralCertVerifier {
        expected_cert_der: pinned_cert_der,
    }))
    .with_no_client_auth();
    tls.alpn_protocols = vec![SILLICON_BUS_ALPN.to_vec()];

    let mut transport = quinn::TransportConfig::default();
    transport.datagram_receive_buffer_size(Some(256 * 1024));
    transport.keep_alive_interval(Some(std::time::Duration::from_secs(2)));
    if let Ok(idle) = std::time::Duration::from_secs(6).try_into() {
        transport.max_idle_timeout(Some(idle));
    }
    let mut client_cfg = quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(tls)
            .map_err(|_| BusError::TlsConfig("quic client config"))?,
    ));
    client_cfg.transport_config(Arc::new(transport));

    let mut endpoint = quinn::Endpoint::client("0.0.0.0:0".parse().expect("valid bind addr"))?;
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
