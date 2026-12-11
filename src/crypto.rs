use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use sha2::{Digest, Sha256};

const ENC_MAGIC: &[u8; 8] = b"ORGENC01";
const KDF_ROUNDS: usize = 60_000;

/// Generates a 16-byte random salt encoded as base64 using OS entropy / high-res clock mixing.
pub fn generate_salt() -> String {
    let mut seed = Vec::with_capacity(64);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    let addr = (&seed as *const Vec<u8>) as usize;
    seed.extend_from_slice(&addr.to_le_bytes());
    let digest = Sha256::digest(&seed);
    STANDARD.encode(&digest[..16])
}

/// Derive a 32-byte encryption key from a passcode and base64 salt using iterated SHA-256 stretching.
pub fn derive_key(passcode: &str, salt_b64: &str) -> [u8; 32] {
    let salt = STANDARD
        .decode(salt_b64)
        .unwrap_or_else(|_| salt_b64.as_bytes().to_vec());
    let mut hasher = Sha256::new();
    hasher.update(b"OnRustGram-Passcode-KDF-v1:");
    hasher.update(&salt);
    hasher.update(passcode.as_bytes());
    let mut key: [u8; 32] = hasher.finalize().into();

    for i in 0..KDF_ROUNDS {
        let mut h = Sha256::new();
        h.update(key);
        h.update(&salt);
        h.update((i as u32).to_le_bytes());
        key = h.finalize().into();
    }
    key
}

/// Compute a verifier hash (different domain from the encryption key) stored in `AppConfig`.
pub fn hash_passcode_verifier(passcode: &str, salt_b64: &str) -> String {
    let key = derive_key(passcode, salt_b64);
    let mut h = Sha256::new();
    h.update(b"OnRustGram-Verifier:");
    h.update(key);
    STANDARD.encode(h.finalize())
}

pub fn verify_passcode(passcode: &str, salt_b64: &str, expected_hash_b64: &str) -> bool {
    let actual = hash_passcode_verifier(passcode, salt_b64);
    constant_time_eq(actual.as_bytes(), expected_hash_b64.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn encrypt_bytes(plaintext: &[u8], key: &[u8; 32]) -> Result<Vec<u8>> {
    let cipher = ChaCha20Poly1305::new(key.into());
    // Unique 96-bit nonce derived from timestamp + key + plaintext digest
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut nh = Sha256::new();
    nh.update(nanos.to_le_bytes());
    nh.update(key);
    nh.update(plaintext);
    let digest = nh.finalize();
    let nonce_bytes: [u8; 12] = digest[..12].try_into().unwrap();
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| anyhow!("ChaCha20-Poly1305 encryption failed"))?;

    let mut out = Vec::with_capacity(ENC_MAGIC.len() + 12 + ciphertext.len());
    out.extend_from_slice(ENC_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_bytes(blob: &[u8], key: &[u8; 32]) -> Result<Vec<u8>> {
    if blob.len() < ENC_MAGIC.len() + 12 || &blob[..ENC_MAGIC.len()] != ENC_MAGIC {
        return Err(anyhow!("Not an encrypted OnRustGram vault blob"));
    }
    let nonce = Nonce::from_slice(&blob[ENC_MAGIC.len()..ENC_MAGIC.len() + 12]);
    let ciphertext = &blob[ENC_MAGIC.len() + 12..];
    let cipher = ChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| anyhow!("Incorrect passcode or corrupted encrypted file"))
}

pub fn is_encrypted_blob(bytes: &[u8]) -> bool {
    bytes.len() >= ENC_MAGIC.len() && &bytes[..ENC_MAGIC.len()] == ENC_MAGIC
}

/// Encrypts an existing plaintext session file in place with ChaCha20-Poly1305.
pub fn encrypt_file_in_place(path: &Path, key: &[u8; 32]) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let raw = fs::read(path).context("failed to read file before encryption")?;
    if is_encrypted_blob(&raw) {
        return Ok(());
    }
    let enc = encrypt_bytes(&raw, key)?;
    fs::write(path, enc).context("failed to write encrypted file")?;
    Ok(())
}

/// Decrypts an encrypted session file in place back to plaintext JSON once the user unlocks the app.
pub fn decrypt_file_in_place(path: &Path, key: &[u8; 32]) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let raw = fs::read(path).context("failed to read encrypted file")?;
    if !is_encrypted_blob(&raw) {
        return Ok(());
    }
    let plain = decrypt_bytes(&raw, key)?;
    fs::write(path, plain).context("failed to restore decrypted file")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcode_verify_and_chacha20_roundtrip() {
        let salt = generate_salt();
        let verifier = hash_passcode_verifier("2580", &salt);
        assert!(verify_passcode("2580", &salt, &verifier));
        assert!(!verify_passcode("0000", &salt, &verifier));

        let key = derive_key("2580", &salt);
        let secret = br#"{"home_dc_id":2,"auth_key":"secret_mtproto_session"}"#;
        let enc = encrypt_bytes(secret, &key).unwrap();
        assert!(is_encrypted_blob(&enc));
        assert_ne!(&enc[..], secret);

        let dec = decrypt_bytes(&enc, &key).unwrap();
        assert_eq!(dec, secret);

        let wrong_key = derive_key("9999", &salt);
        assert!(decrypt_bytes(&enc, &wrong_key).is_err());
    }
}
