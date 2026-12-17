use anyhow::{anyhow, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const ENVELOPE_MAGIC: &str = "CVEC_V1";
pub const INLINE_PREFIX: &str = "CVEC_INLINE_V1:";

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct MasterKey(pub [u8; 32]);

impl MasterKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdfParams {
    pub mem_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            mem_kib: 65_536,
            iterations: 3,
            parallelism: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CvecEnvelope {
    pub magic: String,
    pub kdf: KdfParams,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

pub fn derive_key(password: &str, salt: &[u8; 16], kdf: &KdfParams) -> Result<MasterKey> {
    let params = Params::new(kdf.mem_kib, kdf.iterations, kdf.parallelism, Some(32))
        .map_err(|e| anyhow!("Invalid Argon2id params: {e}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| anyhow!("Argon2id key derivation failed: {e}"))?;
    Ok(MasterKey(key))
}

pub fn encrypt_with_key(
    key: &MasterKey,
    salt: &[u8; 16],
    kdf: &KdfParams,
    plaintext: &[u8],
) -> Result<CvecEnvelope> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce_bytes = [0u8; 24];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = XNonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| anyhow!("XChaCha20-Poly1305 encryption failed"))?;

    Ok(CvecEnvelope {
        magic: ENVELOPE_MAGIC.to_string(),
        kdf: kdf.clone(),
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
    })
}

pub fn encrypt_with_password(
    password: &str,
    kdf: &KdfParams,
    plaintext: &[u8],
) -> Result<CvecEnvelope> {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let key = derive_key(password, &salt, kdf)?;
    encrypt_with_key(&key, &salt, kdf, plaintext)
}

pub fn decrypt_with_key(key: &MasterKey, envelope: &CvecEnvelope) -> Result<Vec<u8>> {
    if envelope.magic != ENVELOPE_MAGIC {
        return Err(anyhow!("Unsupported envelope magic: {}", envelope.magic));
    }
    let nonce_vec = B64
        .decode(&envelope.nonce_b64)
        .context("Invalid base64 nonce")?;
    if nonce_vec.len() != 24 {
        return Err(anyhow!("Invalid XChaCha20 nonce length"));
    }
    let ciphertext = B64
        .decode(&envelope.ciphertext_b64)
        .context("Invalid base64 ciphertext")?;

    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = XNonce::from_slice(&nonce_vec);
    cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| anyhow!("Decryption failed: wrong master password or corrupted data"))
}

pub fn decrypt_with_password(password: &str, envelope: &CvecEnvelope) -> Result<(Vec<u8>, MasterKey, [u8; 16])> {
    let salt_vec = B64
        .decode(&envelope.salt_b64)
        .context("Invalid base64 salt")?;
    if salt_vec.len() != 16 {
        return Err(anyhow!("Invalid salt length"));
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&salt_vec);
    let key = derive_key(password, &salt, &envelope.kdf)?;
    let plaintext = decrypt_with_key(&key, envelope)?;
    Ok((plaintext, key, salt))
}

/// Encrypt a secret snippet into a single-line inline token suitable for ```secret``` blocks.
pub fn encrypt_inline_secret(key: &MasterKey, plaintext: &str) -> Result<String> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce_bytes = [0u8; 24];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| anyhow!("Inline secret encryption failed"))?;
    let mut combined = Vec::with_capacity(24 + ct.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ct);
    Ok(format!("{}{}", INLINE_PREFIX, B64.encode(combined)))
}

pub fn decrypt_inline_secret(key: &MasterKey, token: &str) -> Result<String> {
    let b64 = token
        .trim()
        .strip_prefix(INLINE_PREFIX)
        .ok_or_else(|| anyhow!("Not a valid inline secret token"))?;
    let combined = B64.decode(b64).context("Invalid inline secret base64")?;
    if combined.len() <= 24 {
        return Err(anyhow!("Inline secret payload too short"));
    }
    let (nonce_bytes, ct) = combined.split_at(24);
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = XNonce::from_slice(nonce_bytes);
    let pt = cipher
        .decrypt(nonce, ct)
        .map_err(|_| anyhow!("Inline secret decryption failed"))?;
    String::from_utf8(pt).context("Decrypted inline secret is not valid UTF-8")
}

/// Estimate password strength from 0..=100.
pub fn password_strength(password: &str) -> (u8, &'static str) {
    let len = password.chars().count();
    let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
    let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    let has_symbol = password.chars().any(|c| !c.is_alphanumeric());

    let mut score: u32 = (len.min(20) as u32) * 3;
    let classes = [has_lower, has_upper, has_digit, has_symbol]
        .iter()
        .filter(|&&b| b)
        .count() as u32;
    score += classes * 10;
    let score = score.min(100) as u8;

    let label = match score {
        0..=29 => "Weak",
        30..=59 => "Fair",
        60..=84 => "Strong",
        _ => "Excellent",
    };
    (score, label)
}

/// Generate a cryptographically random password of length `len`.
pub fn generate_password(len: usize) -> String {
    const CHARSET: &[u8] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*-_=+";
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 1];
    for _ in 0..len {
        OsRng.fill_bytes(&mut buf);
        let idx = (buf[0] as usize) % CHARSET.len();
        out.push(CHARSET[idx] as char);
    }
    out
}
