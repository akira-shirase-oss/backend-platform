//! Pure-Rust cryptographic primitives shared across control-plane, `BaaS` data-plane, and
//! worker webhook signing: SHA-256 (FIPS 180-4), HMAC-SHA256 (RFC 2104), PBKDF2-HMAC-SHA256
//! (RFC 8018 / NIST SP 800-132), constant-time comparison, Base64url, hex, CSPRNG tokens,
//! and HS256 JWT mint/verify. Zero extra Cargo dependencies and `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const PBKDF2_ITERATIONS: u32 = 100_000;

/// Constant-time byte slice equality.
pub fn ct_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&a, &b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Cryptographically random bytes from the OS CSPRNG (`/dev/urandom` on Unix),
/// domain-separated and whitened with SHA-256.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0_u8; N];
    #[cfg(unix)]
    {
        use std::io::Read as _;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom")
            && f.read_exact(&mut out).is_ok()
        {
            return out;
        }
    }
    // Fallback if `/dev/urandom` is unavailable: mix UUIDv7 randomness through SHA-256.
    let mut filled = 0;
    let mut ctr = 0_u64;
    while filled < N {
        let mut seed = Vec::with_capacity(40);
        seed.extend_from_slice(Uuid::now_v7().as_bytes());
        seed.extend_from_slice(Uuid::now_v7().as_bytes());
        seed.extend_from_slice(&ctr.to_le_bytes());
        let block = sha256(&seed);
        let take = (N - filled).min(block.len());
        out[filled..filled + take].copy_from_slice(&block[..take]);
        filled += take;
        ctr += 1;
    }
    out
}

/// Generates a random hex token of `2 * N` lowercase hex characters.
pub fn random_hex<const N: usize>() -> String {
    hex_encode(&random_bytes::<N>())
}

/// Lowercase hexadecimal encoding.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

/// Hexadecimal decoding (accepts lowercase or uppercase).
pub fn hex_decode(input: &str) -> Option<Vec<u8>> {
    if !input.len().is_multiple_of(2) {
        return None;
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Base64url encoding without padding (RFC 4648 §5).
pub fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

/// Base64url decoding without padding.
pub fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0_u32;
    let mut bits = 0_u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a' + 26),
            b'0'..=b'9' => u32::from(b - b'0' + 52),
            b'-' => 62,
            b'_' => 63,
            b'=' => continue,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// FIPS 180-4 SHA-256.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let pad_len = (64 - ((data.len() + 9) % 64)) % 64;
    let mut padded = Vec::with_capacity(data.len() + 9 + pad_len);
    padded.extend_from_slice(data);
    padded.push(0x80);
    padded.resize(padded.len() + pad_len, 0);
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let (blocks, _) = padded.as_chunks::<64>();
    for block in blocks {
        sha256_compress(&mut state, block);
    }

    let mut out = [0_u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Hex-encoded SHA-256 digest.
pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256(data))
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0_u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let mut v = *state;
    for i in 0..64 {
        let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
        let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
        let t1 = v[7]
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
        let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
        let t2 = s0.wrapping_add(maj);
        v[7] = v[6];
        v[6] = v[5];
        v[5] = v[4];
        v[4] = v[3].wrapping_add(t1);
        v[3] = v[2];
        v[2] = v[1];
        v[1] = v[0];
        v[0] = t1.wrapping_add(t2);
    }
    for i in 0..8 {
        state[i] = state[i].wrapping_add(v[i]);
    }
}

/// RFC 2104 HMAC-SHA256.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut key_block = [0_u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36_u8; 64];
    let mut opad = [0x5c_u8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);

    let mut outer = [0_u8; 96];
    outer[..64].copy_from_slice(&opad);
    outer[64..].copy_from_slice(&inner_hash);
    sha256(&outer)
}

/// Hex-encoded HMAC-SHA256 signature.
pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    hex_encode(&hmac_sha256(key, data))
}

/// PBKDF2-HMAC-SHA256 single 32-byte block (RFC 8018).
fn pbkdf2_sha256_32(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut salt_block = Vec::with_capacity(salt.len() + 4);
    salt_block.extend_from_slice(salt);
    salt_block.extend_from_slice(&1_u32.to_be_bytes());
    let mut u = hmac_sha256(password, &salt_block);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for (dst, src) in out.iter_mut().zip(u.iter()) {
            *dst ^= *src;
        }
    }
    out
}

/// Hashes a user password with PBKDF2-HMAC-SHA256 and a random 16-byte salt.
/// Format: `pbkdf2_sha256$<iterations>$<salt_hex>$<hash_hex>`.
pub fn hash_password(password: &str) -> String {
    let salt = random_bytes::<16>();
    let derived = pbkdf2_sha256_32(password.as_bytes(), &salt, PBKDF2_ITERATIONS);
    format!(
        "pbkdf2_sha256${PBKDF2_ITERATIONS}${}${}",
        hex_encode(&salt),
        hex_encode(&derived)
    )
}

/// Verifies a password against a stored PBKDF2-HMAC-SHA256 hash in constant time.
pub fn verify_password(password: &str, encoded: &str) -> bool {
    let mut parts = encoded.split('$');
    let (Some("pbkdf2_sha256"), Some(iters_str), Some(salt_hex), Some(hash_hex), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    let Ok(iters) = iters_str.parse::<u32>() else {
        return false;
    };
    if !(1_000..=1_000_000).contains(&iters) {
        return false;
    }
    let (Some(salt), Some(expected)) = (hex_decode(salt_hex), hex_decode(hash_hex)) else {
        return false;
    };
    let derived = pbkdf2_sha256_32(password.as_bytes(), &salt, iters);
    ct_eq(&derived, &expected)
}

/// Claims encoded in per-project end-user HS256 JWTs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JwtClaims {
    /// Subject (`baas_users.id`).
    pub sub: Uuid,
    /// Project slug.
    pub project: String,
    /// User email.
    pub email: String,
    /// Role (`authenticated` or `admin`).
    pub role: String,
    /// Issued-at Unix timestamp (seconds).
    pub iat: i64,
    /// Expiry Unix timestamp (seconds).
    pub exp: i64,
}

/// Signs an HS256 JWT with `secret`.
pub fn sign_jwt(claims: &JwtClaims, secret: &str) -> Result<String, serde_json::Error> {
    let header_b64 = base64url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_json = serde_json::to_vec(claims)?;
    let payload_b64 = base64url_encode(&payload_json);
    let signing_input = format!("{header_b64}.{payload_b64}");
    let sig = hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let sig_b64 = base64url_encode(&sig);
    Ok(format!("{signing_input}.{sig_b64}"))
}

/// Verifies an HS256 JWT signature, expiry (`now_unix`), and expected `project`.
pub fn verify_jwt(
    token: &str,
    secret: &str,
    expected_project: &str,
    now_unix: i64,
) -> Option<JwtClaims> {
    let mut parts = token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(sig_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let signing_input = format!("{header_b64}.{payload_b64}");
    let expected_sig = hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    let provided_sig = base64url_decode(sig_b64)?;
    if !ct_eq(&expected_sig, &provided_sig) {
        return None;
    }
    let header_bytes = base64url_decode(header_b64)?;
    let header_val: serde_json::Value = serde_json::from_slice(&header_bytes).ok()?;
    if header_val.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return None;
    }
    let payload_bytes = base64url_decode(payload_b64)?;
    let claims: JwtClaims = serde_json::from_slice(&payload_bytes).ok()?;
    if claims.project != expected_project || claims.exp <= now_unix {
        return None;
    }
    Some(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_and_hmac_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // RFC 4231 test case 2: key = "Jefe", data = "what do ya want for nothing?"
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn password_hash_and_verify() {
        let hash = hash_password("correct-horse-battery-staple");
        assert!(verify_password("correct-horse-battery-staple", &hash));
        assert!(!verify_password("wrong-password", &hash));
    }

    #[test]
    fn jwt_roundtrip_and_tamper_rejection() {
        let claims = JwtClaims {
            sub: Uuid::now_v7(),
            project: "shop".to_owned(),
            email: "alice@example.com".to_owned(),
            role: "authenticated".to_owned(),
            iat: 1_700_000_000,
            exp: 1_700_003_600,
        };
        let token = sign_jwt(&claims, "super-secret-project-signing-key-32b").expect("sign");
        let parsed = verify_jwt(
            &token,
            "super-secret-project-signing-key-32b",
            "shop",
            1_700_000_100,
        );
        assert_eq!(parsed.as_ref(), Some(&claims));
        // Wrong project rejected
        assert!(
            verify_jwt(
                &token,
                "super-secret-project-signing-key-32b",
                "other",
                1_700_000_100
            )
            .is_none()
        );
        // Expired rejected
        assert!(
            verify_jwt(
                &token,
                "super-secret-project-signing-key-32b",
                "shop",
                1_700_003_600
            )
            .is_none()
        );
        // Wrong secret rejected
        assert!(verify_jwt(&token, "wrong-secret", "shop", 1_700_000_100).is_none());
    }
}
