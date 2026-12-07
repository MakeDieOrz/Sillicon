//! AEAD-encrypted single-port TCP (`5950`) multiplexed transport fallback.
//!
//! When UDP/QUIC (`5951`) is blocked by a proxy (e.g. Surge Snell without `udp-relay`),
//! NAT firewall, or symmetric tunnel, an already-authenticated `SPEC-001` TCP connection can
//! upgrade directly to this AES-256-GCM framed stream using hybrid post-quantum keys derived from
//! `quic_session_token` (`X25519 + ML-KEM-768 + HKDF-SHA384`), requiring zero extra TLS certificates
//! or extra ports.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex, mpsc};

use crate::endpoint::BusTelemetryCounters;
use crate::{
    BusError, ControlMessage, FrameFlags, PriorityClass, RawAudioFrame, RawVideoFrame,
};

/// 4-byte upgrade request sent by client over an authenticated `TCP 5950` socket.
pub const TCP_UPGRADE_REQ_MAGIC: &[u8; 4] = b"STCP";
/// 4-byte upgrade acknowledgement returned by host before switching to AEAD TCP framing.
pub const TCP_UPGRADE_ACK_MAGIC: &[u8; 4] = b"STOK";

const TCP_BUS_AAD: &[u8] = b"sillicon-pq-tcp-bus-v2";
const FRAME_KIND_CONTROL: u8 = 0x01;
const FRAME_KIND_VIDEO: u8 = 0x02;
const FRAME_KIND_AUDIO: u8 = 0x03;
const FRAME_KIND_PING: u8 = 0x04;
const FRAME_KIND_PONG: u8 = 0x05;

const MIN_SEALED_FRAME_LEN: usize = 1 + 16; // 1B kind + 16B AES-128-GCM tag
const MAX_SEALED_FRAME_LEN: usize = 16 * 1024 * 1024 + 64;

const DIR_CLIENT_TO_SERVER: u8 = 0xC1;
const DIR_SERVER_TO_CLIENT: u8 = 0x53;

/// Role determining directional AES-128-GCM keys and nonces over the upgraded TCP stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TcpRole {
    Client,
    Server,
}

/// Aborts the background TCP reader loop when dropped so disconnect frees the socket immediately.
#[derive(Debug)]
pub struct TcpDispatchGuard(tokio::task::JoinHandle<()>);

impl Drop for TcpDispatchGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct TcpEncryptedWriter {
    half: OwnedWriteHalf,
    tx_key: [u8; 32],
    tx_dir: u8,
    tx_seq: u64,
}

impl fmt::Debug for TcpEncryptedWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TcpEncryptedWriter")
            .field("tx_dir", &format_args!("{:#04x}", self.tx_dir))
            .field("tx_seq", &self.tx_seq)
            .finish()
    }
}

fn make_nonce(dir_byte: u8, seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[0] = dir_byte;
    nonce[4..12].copy_from_slice(&seq.to_be_bytes());
    nonce
}

fn epoch_micros_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as u64)
}

fn directional_keys(role: TcpRole, session_token: &[u8; 64]) -> ([u8; 32], u8, [u8; 32], u8) {
    let mut c2s = [0u8; 32];
    let mut s2c = [0u8; 32];
    c2s.copy_from_slice(&session_token[..32]);
    s2c.copy_from_slice(&session_token[32..64]);
    match role {
        TcpRole::Client => (c2s, DIR_CLIENT_TO_SERVER, s2c, DIR_SERVER_TO_CLIENT),
        TcpRole::Server => (s2c, DIR_SERVER_TO_CLIENT, c2s, DIR_CLIENT_TO_SERVER),
    }
}

impl TcpEncryptedWriter {
    async fn write_encrypted_frame(&mut self, kind: u8, payload: &[u8]) -> Result<usize, BusError> {
        if self.tx_seq == u64::MAX {
            return Err(BusError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "tcp AEAD sequence exhausted",
            )));
        }
        let seq = self.tx_seq;
        self.tx_seq = seq + 1;

        let mut in_out = Vec::with_capacity(1 + payload.len() + 16);
        in_out.push(kind);
        in_out.extend_from_slice(payload);

        let unbound = UnboundKey::new(&AES_256_GCM, &self.tx_key)
            .map_err(|_| BusError::TlsConfig("invalid aes-256-gcm key"))?;
        let aead = LessSafeKey::new(unbound);
        let nonce = Nonce::assume_unique_for_key(make_nonce(self.tx_dir, seq));
        aead.seal_in_place_append_tag(nonce, Aad::from(TCP_BUS_AAD), &mut in_out)
            .map_err(|_| BusError::Io(io::Error::other("tcp aead seal failed")))?;

        let frame_len = u32::try_from(in_out.len()).map_err(|_| {
            BusError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tcp frame too large",
            ))
        })?;
        self.half.write_all(&frame_len.to_be_bytes()).await?;
        self.half.write_all(&in_out).await?;
        self.half.flush().await?;
        Ok(4 + in_out.len())
    }
}

async fn read_encrypted_frame(
    half: &mut OwnedReadHalf,
    rx_key: &[u8; 32],
    rx_dir: u8,
    rx_seq: &mut u64,
) -> Result<Vec<u8>, BusError> {
    if *rx_seq == u64::MAX {
        return Err(BusError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "tcp AEAD sequence exhausted",
        )));
    }
    let mut len_buf = [0u8; 4];
    half.read_exact(&mut len_buf).await?;
    let ct_len = u32::from_be_bytes(len_buf) as usize;
    if !(MIN_SEALED_FRAME_LEN..=MAX_SEALED_FRAME_LEN).contains(&ct_len) {
        return Err(BusError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("tcp frame length out of bounds: {ct_len}"),
        )));
    }

    let mut buf = vec![0u8; ct_len];
    half.read_exact(&mut buf).await?;

    let seq = *rx_seq;
    *rx_seq = seq + 1;

    let unbound = UnboundKey::new(&AES_256_GCM, rx_key)
        .map_err(|_| BusError::TlsConfig("invalid aes-256-gcm key"))?;
    let aead = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(make_nonce(rx_dir, seq));
    let pt = aead
        .open_in_place(nonce, Aad::from(TCP_BUS_AAD), &mut buf)
        .map_err(|_| {
            BusError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "tcp aead authentication failed",
            ))
        })?;
    Ok(pt.to_vec())
}

/// Encrypted single-connection TCP control & media bus matching `QuinnControlBus`'s async surface.
#[derive(Debug, Clone)]
pub struct TcpControlBus {
    writer: Arc<Mutex<TcpEncryptedWriter>>,
    telemetry: Arc<BusTelemetryCounters>,
    rtt_us: Arc<AtomicU64>,
}

impl TcpControlBus {
    pub fn telemetry(&self) -> &Arc<BusTelemetryCounters> {
        &self.telemetry
    }

    pub fn rtt_ms(&self) -> f32 {
        self.rtt_us.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub async fn send(&self, msg: &ControlMessage) -> Result<(), BusError> {
        let frame = msg.encode_frame(FrameFlags::empty())?;
        let prio = msg.priority();
        let bytes = {
            let mut guard = self.writer.lock().await;
            guard.write_encrypted_frame(FRAME_KIND_CONTROL, &frame).await?
        };
        self.telemetry.record_tx(prio, bytes, false);
        Ok(())
    }

    pub async fn send_video_frame(&self, frame: &RawVideoFrame) -> Result<(), BusError> {
        let encoded = frame.encode();
        let bytes = {
            let mut guard = self.writer.lock().await;
            guard
                .write_encrypted_frame(FRAME_KIND_VIDEO, &encoded)
                .await?
        };
        self.telemetry
            .record_tx(PriorityClass::P1WindowState, bytes, false);
        Ok(())
    }

    pub async fn send_audio_frame(&self, frame: &RawAudioFrame) -> Result<(), BusError> {
        let encoded = frame.encode();
        let bytes = {
            let mut guard = self.writer.lock().await;
            guard
                .write_encrypted_frame(FRAME_KIND_AUDIO, &encoded)
                .await?
        };
        self.telemetry
            .record_tx(PriorityClass::P1WindowState, bytes, false);
        Ok(())
    }

    pub async fn send_keepalive_ping(&self) -> Result<(), BusError> {
        let now_us = epoch_micros_now();
        let mut guard = self.writer.lock().await;
        let _ = guard
            .write_encrypted_frame(FRAME_KIND_PING, &now_us.to_be_bytes())
            .await?;
        Ok(())
    }

    async fn send_keepalive_pong(&self, echoed_ts: [u8; 8]) -> Result<(), BusError> {
        let mut guard = self.writer.lock().await;
        let _ = guard
            .write_encrypted_frame(FRAME_KIND_PONG, &echoed_ts)
            .await?;
        Ok(())
    }
}

/// Client-side TCP upgrade handshake sent immediately after `SPEC-001` / `SPEC-002` completes.
pub async fn client_upgrade_tcp_stream(stream: &mut TcpStream) -> Result<(), BusError> {
    let _ = stream.set_nodelay(true);
    stream.write_all(TCP_UPGRADE_REQ_MAGIC).await?;
    stream.flush().await?;
    let mut ack = [0u8; 4];
    stream.read_exact(&mut ack).await?;
    if &ack != TCP_UPGRADE_ACK_MAGIC {
        return Err(BusError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unexpected tcp upgrade ack: {ack:?}"),
        )));
    }
    Ok(())
}

/// Server-side wait for optional client upgrade request (`STCP` -> `STOK`).
/// Returns `false` cleanly on EOF (when normal QUIC client closes TCP) or timeout.
pub async fn server_wait_tcp_upgrade(stream: &mut TcpStream, timeout: Duration) -> bool {
    let mut magic = [0u8; 4];
    match tokio::time::timeout(timeout, stream.read_exact(&mut magic)).await {
        Ok(Ok(_)) if &magic == TCP_UPGRADE_REQ_MAGIC => {
            if stream.write_all(TCP_UPGRADE_ACK_MAGIC).await.is_err() {
                return false;
            }
            if stream.flush().await.is_err() {
                return false;
            }
            let _ = stream.set_nodelay(true);
            true
        }
        _ => false,
    }
}

/// Spawns an encrypted TCP control bus (server or non-media client).
pub fn spawn_tcp_bus(
    stream: TcpStream,
    role: TcpRole,
    session_token: &[u8; 64],
    telemetry: Arc<BusTelemetryCounters>,
) -> (TcpControlBus, mpsc::Receiver<ControlMessage>, TcpDispatchGuard) {
    spawn_tcp_bus_inner(stream, role, session_token, telemetry, false)
        .map_control_only()
}

/// Spawns an encrypted TCP control + video + audio bus (media client / seamless window).
pub fn spawn_tcp_bus_with_media(
    stream: TcpStream,
    role: TcpRole,
    session_token: &[u8; 64],
    telemetry: Arc<BusTelemetryCounters>,
) -> (
    TcpControlBus,
    mpsc::Receiver<ControlMessage>,
    mpsc::Receiver<RawVideoFrame>,
    mpsc::Receiver<RawAudioFrame>,
    TcpDispatchGuard,
) {
    let (bus, ctrl_rx, v_rx, a_rx, guard) =
        spawn_tcp_bus_inner(stream, role, session_token, telemetry, true).unwrap_media();
    (bus, ctrl_rx, v_rx, a_rx, guard)
}

enum InnerSpawn {
    ControlOnly {
        bus: TcpControlBus,
        ctrl_rx: mpsc::Receiver<ControlMessage>,
        guard: TcpDispatchGuard,
    },
    WithMedia {
        bus: TcpControlBus,
        ctrl_rx: mpsc::Receiver<ControlMessage>,
        video_rx: mpsc::Receiver<RawVideoFrame>,
        audio_rx: mpsc::Receiver<RawAudioFrame>,
        guard: TcpDispatchGuard,
    },
}

impl InnerSpawn {
    fn map_control_only(self) -> (TcpControlBus, mpsc::Receiver<ControlMessage>, TcpDispatchGuard) {
        match self {
            Self::ControlOnly {
                bus,
                ctrl_rx,
                guard,
            } => (bus, ctrl_rx, guard),
            Self::WithMedia {
                bus,
                ctrl_rx,
                guard,
                ..
            } => (bus, ctrl_rx, guard),
        }
    }

    fn unwrap_media(
        self,
    ) -> (
        TcpControlBus,
        mpsc::Receiver<ControlMessage>,
        mpsc::Receiver<RawVideoFrame>,
        mpsc::Receiver<RawAudioFrame>,
        TcpDispatchGuard,
    ) {
        match self {
            Self::WithMedia {
                bus,
                ctrl_rx,
                video_rx,
                audio_rx,
                guard,
            } => (bus, ctrl_rx, video_rx, audio_rx, guard),
            Self::ControlOnly { .. } => unreachable!("media channels always created when requested"),
        }
    }
}

fn spawn_tcp_bus_inner(
    stream: TcpStream,
    role: TcpRole,
    session_token: &[u8; 64],
    telemetry: Arc<BusTelemetryCounters>,
    with_media: bool,
) -> InnerSpawn {
    let _ = stream.set_nodelay(true);
    let (mut read_half, write_half) = stream.into_split();
    let (tx_key, tx_dir, rx_key, rx_dir) = directional_keys(role, session_token);
    let rtt_us = Arc::new(AtomicU64::new(0));

    let bus = TcpControlBus {
        writer: Arc::new(Mutex::new(TcpEncryptedWriter {
            half: write_half,
            tx_key,
            tx_dir,
            tx_seq: 1,
        })),
        telemetry: telemetry.clone(),
        rtt_us: rtt_us.clone(),
    };

    let (ctrl_tx, ctrl_rx) = mpsc::channel(256);
    let (video_tx, video_rx) = if with_media {
        let (tx, rx) = mpsc::channel(128);
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };
    let (audio_tx, audio_rx) = if with_media {
        let (tx, rx) = mpsc::channel(256);
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    let reader_bus = bus.clone();
    let reader_task = tokio::spawn(async move {
        let mut rx_seq = 1u64;
        while let Ok(pt) = read_encrypted_frame(&mut read_half, &rx_key, rx_dir, &mut rx_seq).await
        {
            let Some((&kind, payload)) = pt.split_first() else {
                break;
            };
            match kind {
                FRAME_KIND_CONTROL => {
                    if let Ok(msg) = crate::endpoint::decode_control_frame(payload) {
                        telemetry.record_rx(msg.priority(), payload.len());
                        if ctrl_tx.send(msg).await.is_err() {
                            break;
                        }
                    }
                }
                FRAME_KIND_VIDEO => {
                    if let Some(vtx) = &video_tx
                        && let Ok(frame) = RawVideoFrame::decode(Bytes::copy_from_slice(payload))
                    {
                        telemetry.record_rx(PriorityClass::P1WindowState, payload.len());
                        if vtx.send(frame).await.is_err() {
                            break;
                        }
                    }
                }
                FRAME_KIND_AUDIO => {
                    if let Some(atx) = &audio_tx
                        && let Ok(frame) = RawAudioFrame::decode(Bytes::copy_from_slice(payload))
                    {
                        telemetry.record_rx(PriorityClass::P1WindowState, payload.len());
                        if atx.send(frame).await.is_err() {
                            break;
                        }
                    }
                }
                FRAME_KIND_PING => {
                    if let Ok(ts) = <[u8; 8]>::try_from(payload) {
                        let pong_bus = reader_bus.clone();
                        tokio::spawn(async move {
                            let _ = pong_bus.send_keepalive_pong(ts).await;
                        });
                    }
                }
                FRAME_KIND_PONG => {
                    if let Ok(ts) = <[u8; 8]>::try_from(payload) {
                        let sent_us = u64::from_be_bytes(ts);
                        let delta = epoch_micros_now().saturating_sub(sent_us);
                        rtt_us.store(delta, Ordering::Relaxed);
                    }
                }
                _ => {}
            }
        }
    });

    let guard = TcpDispatchGuard(reader_task);
    match (video_rx, audio_rx) {
        (Some(v_rx), Some(a_rx)) => InnerSpawn::WithMedia {
            bus,
            ctrl_rx,
            video_rx: v_rx,
            audio_rx: a_rx,
            guard,
        },
        _ => InnerSpawn::ControlOnly {
            bus,
            ctrl_rx,
            guard,
        },
    }
}
