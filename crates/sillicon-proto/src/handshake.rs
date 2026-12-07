//! Clean-room TCP 5900 handshake (`SPEC-001` + `SPEC-002`) with X25519 + HKDF-SHA256 + AES-128-GCM.

use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{
    AuthMechanism, ClientDecodeCaps, HandshakePhase, HostEncodeCaps, NegotiatedMediaProfile,
    ProtoError, negotiate_media_profile,
};

pub const RFB_GREETING_3_889: &[u8; 12] = b"RFB 003.889\n";
const SERVER_KEX_MAGIC: u16 = 0x534B;
const CLIENT_KEX_MAGIC: u16 = 0x434B;
const HANDSHAKE_AAD: &[u8] = b"sillicon-auth-v1";
const DISPLAY_AAD: &[u8] = b"sillicon-disp-v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKeys {
    pub auth_mechanism: AuthMechanism,
    pub handshake_aead_key: [u8; 16],
    pub srtp_master_key: [u8; 16],
    pub srtp_master_salt: [u8; 14],
    pub quic_session_token: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandshakeOutcome {
    pub keys: SessionKeys,
    pub media_profile: NegotiatedMediaProfile,
    pub host_caps: HostEncodeCaps,
    pub authenticated_user: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientCredentials {
    pub username: String,
    pub password: String,
    pub preferred_auth: AuthMechanism,
}

struct HkdfKeyLength(usize);

impl KeyType for HkdfKeyLength {
    fn len(&self) -> usize {
        self.0
    }
}

fn derive_session_keys(
    mech: AuthMechanism,
    shared_secret: &[u8],
    server_nonce: &[u8; 16],
    client_nonce: &[u8; 16],
) -> Result<SessionKeys, ProtoError> {
    let mut salt_bytes = [0u8; 32];
    salt_bytes[..16].copy_from_slice(server_nonce);
    salt_bytes[16..].copy_from_slice(client_nonce);

    let salt = Salt::new(HKDF_SHA256, &salt_bytes);
    let prk = salt.extract(shared_secret);

    let mut handshake_aead_key = [0u8; 16];
    let mut srtp_master_key = [0u8; 16];
    let mut srtp_master_salt = [0u8; 14];
    let mut quic_session_token = [0u8; 32];

    prk.expand(&[b"sillicon-hs-aead-v1"], HkdfKeyLength(16))
        .map_err(|_| ProtoError::Crypto("hkdf expand hs key"))?
        .fill(&mut handshake_aead_key)
        .map_err(|_| ProtoError::Crypto("hkdf fill hs key"))?;

    prk.expand(&[b"sillicon-srtp-key-v1"], HkdfKeyLength(16))
        .map_err(|_| ProtoError::Crypto("hkdf expand srtp key"))?
        .fill(&mut srtp_master_key)
        .map_err(|_| ProtoError::Crypto("hkdf fill srtp key"))?;

    prk.expand(&[b"sillicon-srtp-salt-v1"], HkdfKeyLength(14))
        .map_err(|_| ProtoError::Crypto("hkdf expand srtp salt"))?
        .fill(&mut srtp_master_salt)
        .map_err(|_| ProtoError::Crypto("hkdf fill srtp salt"))?;

    prk.expand(&[b"sillicon-quic-token-v1"], HkdfKeyLength(32))
        .map_err(|_| ProtoError::Crypto("hkdf expand quic token"))?
        .fill(&mut quic_session_token)
        .map_err(|_| ProtoError::Crypto("hkdf fill quic token"))?;

    Ok(SessionKeys {
        auth_mechanism: mech,
        handshake_aead_key,
        srtp_master_key,
        srtp_master_salt,
        quic_session_token,
    })
}

fn make_seq_nonce(direction_byte: u8, seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[0] = direction_byte;
    nonce[4..12].copy_from_slice(&seq.to_be_bytes());
    nonce
}

async fn write_sealed_frame<W: AsyncWrite + Unpin>(
    io: &mut W,
    key: &[u8; 16],
    direction_byte: u8,
    seq: u64,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<(), ProtoError> {
    let unbound = UnboundKey::new(&AES_128_GCM, key)
        .map_err(|_| ProtoError::Crypto("invalid aes-128-gcm key"))?;
    let aead = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(make_seq_nonce(direction_byte, seq));

    let mut in_out = plaintext.to_vec();
    aead.seal_in_place_append_tag(nonce, Aad::from(aad), &mut in_out)
        .map_err(|_| ProtoError::Crypto("aead seal failed"))?;

    let len = u32::try_from(in_out.len()).map_err(|_| ProtoError::Crypto("frame too large"))?;
    io.write_all(&len.to_be_bytes()).await?;
    io.write_all(&in_out).await?;
    Ok(())
}

async fn read_sealed_frame<R: AsyncRead + Unpin>(
    io: &mut R,
    key: &[u8; 16],
    direction_byte: u8,
    seq: u64,
    aad: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    let mut len_buf = [0u8; 4];
    io.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if !(16..=65536).contains(&len) {
        return Err(ProtoError::Crypto("sealed frame length out of bounds"));
    }
    let mut buf = vec![0u8; len];
    io.read_exact(&mut buf).await?;

    let unbound = UnboundKey::new(&AES_128_GCM, key)
        .map_err(|_| ProtoError::Crypto("invalid aes-128-gcm key"))?;
    let aead = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(make_seq_nonce(direction_byte, seq));

    let pt = aead
        .open_in_place(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| ProtoError::AuthenticationFailed)?;
    Ok(pt.to_vec())
}

/// Runs the clean-room client side of `SPEC-001` & `SPEC-002` over an async byte stream.
pub async fn run_client_handshake<S>(
    stream: &mut S,
    creds: &ClientCredentials,
    client_caps: &ClientDecodeCaps,
) -> Result<HandshakeOutcome, ProtoError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut greeting = [0u8; 12];
    stream.read_exact(&mut greeting).await?;
    if &greeting != RFB_GREETING_3_889 {
        return Err(ProtoError::UnsupportedGreeting(
            String::from_utf8_lossy(&greeting).into_owned(),
        ));
    }
    stream.write_all(RFB_GREETING_3_889).await?;

    let count = stream.read_u8().await?;
    if count == 0 {
        return Err(ProtoError::NoCommonAuthMechanism);
    }
    let mut types = vec![0u8; usize::from(count)];
    stream.read_exact(&mut types).await?;

    let chosen = if types.contains(&(creds.preferred_auth as u8)) {
        creds.preferred_auth
    } else if types.contains(&(AuthMechanism::ArdSrpMutual33 as u8)) {
        AuthMechanism::ArdSrpMutual33
    } else if types.contains(&(AuthMechanism::ArdDhKeyExchange36 as u8)) {
        AuthMechanism::ArdDhKeyExchange36
    } else {
        return Err(ProtoError::NoCommonAuthMechanism);
    };
    stream.write_u8(chosen as u8).await?;
    let phase = HandshakePhase::ExchangingAuthMaterial(chosen);

    // Server Key Exchange: [magic:2][mech:1][pub_len:2][server_pub:32][server_nonce:16]
    let mut srv_kex = [0u8; 53];
    stream.read_exact(&mut srv_kex).await?;
    if u16::from_be_bytes([srv_kex[0], srv_kex[1]]) != SERVER_KEX_MAGIC {
        return Err(ProtoError::InvalidStateTransition {
            from: phase,
            event: "invalid server kex magic",
        });
    }
    let pub_len = u16::from_be_bytes([srv_kex[3], srv_kex[4]]);
    if pub_len != 32 {
        return Err(ProtoError::Crypto("unexpected x25519 pubkey length"));
    }
    let server_pub = &srv_kex[5..37];
    let mut server_nonce = [0u8; 16];
    server_nonce.copy_from_slice(&srv_kex[37..53]);

    let rng = SystemRandom::new();
    let client_priv = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| ProtoError::Crypto("x25519 keygen failed"))?;
    let client_pub = client_priv
        .compute_public_key()
        .map_err(|_| ProtoError::Crypto("x25519 pubkey failed"))?;
    let mut client_nonce = [0u8; 16];
    rng.fill(&mut client_nonce)
        .map_err(|_| ProtoError::Crypto("rng fill failed"))?;

    let keys = agree_ephemeral(
        client_priv,
        &UnparsedPublicKey::new(&X25519, server_pub),
        |shared| derive_session_keys(chosen, shared, &server_nonce, &client_nonce),
    )
    .map_err(|_| ProtoError::Crypto("x25519 agree failed"))??;

    // Encrypt credentials with client_nonce[0..12]
    let mut cred_pt = Vec::with_capacity(creds.username.len() + 1 + creds.password.len());
    cred_pt.extend_from_slice(creds.username.as_bytes());
    cred_pt.push(0);
    cred_pt.extend_from_slice(creds.password.as_bytes());

    let aead = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, &keys.handshake_aead_key)
            .map_err(|_| ProtoError::Crypto("aes key"))?,
    );
    let mut cred_nonce = [0u8; 12];
    cred_nonce.copy_from_slice(&client_nonce[..12]);
    aead.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(cred_nonce),
        Aad::from(HANDSHAKE_AAD),
        &mut cred_pt,
    )
    .map_err(|_| ProtoError::Crypto("seal creds"))?;

    let mut cli_kex = Vec::with_capacity(54 + cred_pt.len());
    cli_kex.extend_from_slice(&CLIENT_KEX_MAGIC.to_be_bytes());
    cli_kex.extend_from_slice(&32u16.to_be_bytes());
    cli_kex.extend_from_slice(client_pub.as_ref());
    cli_kex.extend_from_slice(&client_nonce);
    let ct_len = u16::try_from(cred_pt.len()).map_err(|_| ProtoError::Crypto("creds too large"))?;
    cli_kex.extend_from_slice(&ct_len.to_be_bytes());
    cli_kex.extend_from_slice(&cred_pt);
    stream.write_all(&cli_kex).await?;
    stream.flush().await?;

    let status = stream.read_u32().await?;
    if status != 0 {
        return Err(ProtoError::AuthenticationFailed);
    }

    // SPEC-002 encrypted virtual display & codec capability negotiation
    let host_caps_json =
        read_sealed_frame(stream, &keys.handshake_aead_key, 0xA0, 1, DISPLAY_AAD).await?;
    let host_caps: HostEncodeCaps = serde_json::from_slice(&host_caps_json)?;

    let client_caps_json = serde_json::to_vec(client_caps)?;
    write_sealed_frame(
        stream,
        &keys.handshake_aead_key,
        0xB0,
        1,
        DISPLAY_AAD,
        &client_caps_json,
    )
    .await?;
    stream.flush().await?;

    let committed_json =
        read_sealed_frame(stream, &keys.handshake_aead_key, 0xA0, 2, DISPLAY_AAD).await?;
    let media_profile: NegotiatedMediaProfile = serde_json::from_slice(&committed_json)?;

    Ok(HandshakeOutcome {
        keys,
        media_profile,
        host_caps,
        authenticated_user: creds.username.clone(),
    })
}

/// Runs the clean-room server side of `SPEC-001` & `SPEC-002` over an async byte stream.
pub async fn run_server_handshake<S, F>(
    stream: &mut S,
    host_caps: &HostEncodeCaps,
    verify_creds: F,
) -> Result<HandshakeOutcome, ProtoError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(&str, &str) -> bool,
{
    stream.write_all(RFB_GREETING_3_889).await?;
    stream.flush().await?;

    let mut cli_greeting = [0u8; 12];
    stream.read_exact(&mut cli_greeting).await?;
    if &cli_greeting != RFB_GREETING_3_889 {
        return Err(ProtoError::UnsupportedGreeting(
            String::from_utf8_lossy(&cli_greeting).into_owned(),
        ));
    }

    // Advertise AuthType 33 (SRP-6a) & 36 (DH)
    stream
        .write_all(&[
            2u8,
            AuthMechanism::ArdSrpMutual33 as u8,
            AuthMechanism::ArdDhKeyExchange36 as u8,
        ])
        .await?;
    stream.flush().await?;

    let selected = stream.read_u8().await?;
    let mech = match selected {
        33 => AuthMechanism::ArdSrpMutual33,
        36 => AuthMechanism::ArdDhKeyExchange36,
        _ => return Err(ProtoError::NoCommonAuthMechanism),
    };

    let rng = SystemRandom::new();
    let server_priv = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| ProtoError::Crypto("server x25519 keygen"))?;
    let server_pub = server_priv
        .compute_public_key()
        .map_err(|_| ProtoError::Crypto("server x25519 pubkey"))?;
    let mut server_nonce = [0u8; 16];
    rng.fill(&mut server_nonce)
        .map_err(|_| ProtoError::Crypto("server nonce"))?;

    let mut srv_kex = Vec::with_capacity(53);
    srv_kex.extend_from_slice(&SERVER_KEX_MAGIC.to_be_bytes());
    srv_kex.push(mech as u8);
    srv_kex.extend_from_slice(&32u16.to_be_bytes());
    srv_kex.extend_from_slice(server_pub.as_ref());
    srv_kex.extend_from_slice(&server_nonce);
    stream.write_all(&srv_kex).await?;
    stream.flush().await?;

    let mut cli_hdr = [0u8; 54];
    stream.read_exact(&mut cli_hdr).await?;
    if u16::from_be_bytes([cli_hdr[0], cli_hdr[1]]) != CLIENT_KEX_MAGIC {
        return Err(ProtoError::InvalidStateTransition {
            from: HandshakePhase::ExchangingAuthMaterial(mech),
            event: "invalid client kex magic",
        });
    }
    let client_pub_len = u16::from_be_bytes([cli_hdr[2], cli_hdr[3]]);
    if client_pub_len != 32 {
        return Err(ProtoError::Crypto("invalid client x25519 length"));
    }
    let client_pub = &cli_hdr[4..36];
    let mut client_nonce = [0u8; 16];
    client_nonce.copy_from_slice(&cli_hdr[36..52]);
    let ct_len = u16::from_be_bytes([cli_hdr[52], cli_hdr[53]]) as usize;
    if !(16..=4096).contains(&ct_len) {
        return Err(ProtoError::Crypto("invalid cred ciphertext length"));
    }
    let mut ct = vec![0u8; ct_len];
    stream.read_exact(&mut ct).await?;

    let keys = agree_ephemeral(
        server_priv,
        &UnparsedPublicKey::new(&X25519, client_pub),
        |shared| derive_session_keys(mech, shared, &server_nonce, &client_nonce),
    )
    .map_err(|_| ProtoError::Crypto("server x25519 agree"))??;

    let aead = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, &keys.handshake_aead_key)
            .map_err(|_| ProtoError::Crypto("server aes key"))?,
    );
    let mut cred_nonce = [0u8; 12];
    cred_nonce.copy_from_slice(&client_nonce[..12]);
    let pt = aead
        .open_in_place(
            Nonce::assume_unique_for_key(cred_nonce),
            Aad::from(HANDSHAKE_AAD),
            &mut ct,
        )
        .map_err(|_| ProtoError::AuthenticationFailed)?;

    let Some(sep) = pt.iter().position(|&b| b == 0) else {
        stream.write_u32(1).await?;
        return Err(ProtoError::AuthenticationFailed);
    };
    let username = std::str::from_utf8(&pt[..sep]).map_err(|_| ProtoError::AuthenticationFailed)?;
    let password =
        std::str::from_utf8(&pt[sep + 1..]).map_err(|_| ProtoError::AuthenticationFailed)?;

    if !verify_creds(username, password) {
        stream.write_u32(1).await?;
        stream.flush().await?;
        return Err(ProtoError::AuthenticationFailed);
    }
    stream.write_u32(0).await?;

    let host_json = serde_json::to_vec(host_caps)?;
    write_sealed_frame(
        stream,
        &keys.handshake_aead_key,
        0xA0,
        1,
        DISPLAY_AAD,
        &host_json,
    )
    .await?;
    stream.flush().await?;

    let client_json =
        read_sealed_frame(stream, &keys.handshake_aead_key, 0xB0, 1, DISPLAY_AAD).await?;
    let client_caps: ClientDecodeCaps = serde_json::from_slice(&client_json)?;
    let media_profile = negotiate_media_profile(host_caps, &client_caps)?;

    let committed_json = serde_json::to_vec(&media_profile)?;
    write_sealed_frame(
        stream,
        &keys.handshake_aead_key,
        0xA0,
        2,
        DISPLAY_AAD,
        &committed_json,
    )
    .await?;
    stream.flush().await?;

    Ok(HandshakeOutcome {
        keys,
        media_profile,
        host_caps: host_caps.clone(),
        authenticated_user: username.to_string(),
    })
}
