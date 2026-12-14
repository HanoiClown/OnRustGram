use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

const ENC_MAGIC: &[u8; 8] = b"ORGENC01";
const ENC_STR_PREFIX: &str = "ORGENC01:";
const VERIFIER_V2_PREFIX: &str = "v2:";
const LEGACY_KDF_ROUNDS: usize = 60_000;

/// Generates a 16-byte cryptographically secure random salt using OS CSPRNG (`getrandom`).
pub fn generate_salt() -> String {
    let mut salt = [0u8; 16];
    getrandom::getrandom(&mut salt).expect("OS CSPRNG unavailable for salt generation");
    let out = STANDARD.encode(salt);
    salt.zeroize();
    out
}

/// Restrict directory permissions to owner-only (`0700`) on Unix systems.
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Atomically writes a sensitive file with strict owner-only (`0600`) permissions on Unix.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let tmp = path.with_extension("tmp.sec");

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        let _ = fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    }

    #[cfg(not(unix))]
    {
        fs::write(&tmp, bytes)?;
    }

    if let Err(err) = fs::rename(&tmp, path) {
        // On Windows, rename can fail if target exists on some filesystems; replace safely.
        if path.exists() {
            let _ = fs::remove_file(path);
            fs::rename(&tmp, path).map_err(|_| err)?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
    }
    Ok(())
}

/// Derive a 32-byte encryption key using memory-hard Argon2id (32 MiB, 3 iterations, 1 lane).
pub fn derive_key_v2(passcode: &str, salt_b64: &str) -> [u8; 32] {
    let salt = STANDARD
        .decode(salt_b64)
        .unwrap_or_else(|_| salt_b64.as_bytes().to_vec());
    let params = Params::new(32 * 1024, 3, 1, Some(32)).expect("valid Argon2id params");
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    if argon2
        .hash_password_into(passcode.as_bytes(), &salt, &mut key)
        .is_err()
    {
        // Fallback only if salt is malformed (<8 bytes) from a synthetic caller
        return derive_key_legacy_v1(passcode, salt_b64);
    }
    key
}

/// Backward-compatible v1 KDF for existing vaults created before v1.2.1.
fn derive_key_legacy_v1(passcode: &str, salt_b64: &str) -> [u8; 32] {
    let salt = STANDARD
        .decode(salt_b64)
        .unwrap_or_else(|_| salt_b64.as_bytes().to_vec());
    let mut hasher = Sha256::new();
    hasher.update(b"OnRustGram-Passcode-KDF-v1:");
    hasher.update(&salt);
    hasher.update(passcode.as_bytes());
    let mut key: [u8; 32] = hasher.finalize().into();

    for i in 0..LEGACY_KDF_ROUNDS {
        let mut h = Sha256::new();
        h.update(key);
        h.update(&salt);
        h.update((i as u32).to_le_bytes());
        key = h.finalize().into();
    }
    key
}

/// Derives the appropriate 32-byte key matching the stored verifier format (`v2:` Argon2id vs legacy v1).
pub fn derive_key_for_verifier(
    passcode: &str,
    salt_b64: &str,
    stored_verifier: Option<&str>,
) -> [u8; 32] {
    match stored_verifier {
        Some(v) if !v.starts_with(VERIFIER_V2_PREFIX) => derive_key_legacy_v1(passcode, salt_b64),
        _ => derive_key_v2(passcode, salt_b64),
    }
}

/// Derive a 32-byte encryption key using Argon2id (default for all new vaults).
pub fn derive_key(passcode: &str, salt_b64: &str) -> [u8; 32] {
    derive_key_v2(passcode, salt_b64)
}

/// Compute a domain-separated Argon2id (`v2:`) verifier hash stored in `AppConfig`.
pub fn hash_passcode_verifier(passcode: &str, salt_b64: &str) -> String {
    let mut key = derive_key_v2(passcode, salt_b64);
    let mut h = Sha256::new();
    h.update(b"OnRustGram-Verifier-v2:");
    h.update(key);
    key.zeroize();
    format!("{VERIFIER_V2_PREFIX}{}", STANDARD.encode(h.finalize()))
}

fn hash_passcode_verifier_legacy_v1(passcode: &str, salt_b64: &str) -> String {
    let mut key = derive_key_legacy_v1(passcode, salt_b64);
    let mut h = Sha256::new();
    h.update(b"OnRustGram-Verifier:");
    h.update(key);
    key.zeroize();
    STANDARD.encode(h.finalize())
}

pub fn verify_passcode(passcode: &str, salt_b64: &str, expected_hash_b64: &str) -> bool {
    let actual = if expected_hash_b64.starts_with(VERIFIER_V2_PREFIX) {
        hash_passcode_verifier(passcode, salt_b64)
    } else {
        hash_passcode_verifier_legacy_v1(passcode, salt_b64)
    };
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

/// Encrypt bytes using ChaCha20-Poly1305 with a true 96-bit OS CSPRNG nonce.
pub fn encrypt_bytes(plaintext: &[u8], key: &[u8; 32]) -> Result<Vec<u8>> {
    let cipher = ChaCha20Poly1305::new(key.into());
    let mut nonce_bytes = [0u8; 12];
    getrandom::getrandom(&mut nonce_bytes)
        .map_err(|e| anyhow!("OS CSPRNG failed for AEAD nonce: {e}"))?;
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

/// Encrypts a short secret string (such as SOCKS5 proxy password) for safe storage in AppConfig.
pub fn encrypt_secret_string(plain: &str, key: &[u8; 32]) -> Result<String> {
    if plain.is_empty() || plain.starts_with(ENC_STR_PREFIX) {
        return Ok(plain.to_string());
    }
    let blob = encrypt_bytes(plain.as_bytes(), key)?;
    Ok(format!("{ENC_STR_PREFIX}{}", STANDARD.encode(blob)))
}

/// Decrypts an `ORGENC01:`-prefixed secret string back to plaintext (returns untouched if not prefixed).
pub fn decrypt_secret_string(val: &str, key: &[u8; 32]) -> Result<String> {
    let Some(b64) = val.strip_prefix(ENC_STR_PREFIX) else {
        return Ok(val.to_string());
    };
    let blob = STANDARD
        .decode(b64)
        .map_err(|_| anyhow!("Invalid base64 encrypted secret"))?;
    let mut plain = decrypt_bytes(&blob, key)?;
    let s = String::from_utf8(plain.clone())
        .map_err(|_| anyhow!("Decrypted secret is not valid UTF-8"))?;
    plain.zeroize();
    Ok(s)
}

/// Encrypts an existing plaintext session file in place with ChaCha20-Poly1305 and 0600 permissions.
pub fn encrypt_file_in_place(path: &Path, key: &[u8; 32]) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let mut raw = fs::read(path).context("failed to read file before encryption")?;
    if is_encrypted_blob(&raw) {
        raw.zeroize();
        return Ok(());
    }
    let enc = encrypt_bytes(&raw, key)?;
    raw.zeroize();
    write_private_file(path, &enc).context("failed to write encrypted file")?;
    Ok(())
}

/// Decrypts an encrypted session file in place (used ONLY when user explicitly disables passcode lock).
pub fn decrypt_file_in_place(path: &Path, key: &[u8; 32]) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let raw = fs::read(path).context("failed to read encrypted file")?;
    if !is_encrypted_blob(&raw) {
        return Ok(());
    }
    let mut plain = decrypt_bytes(&raw, key)?;
    let res = write_private_file(path, &plain).context("failed to restore decrypted file");
    plain.zeroize();
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcode_verify_argon2id_and_chacha20_roundtrip() {
        let salt1 = generate_salt();
        let salt2 = generate_salt();
        assert_ne!(salt1, salt2, "OS CSPRNG must produce unique salts");

        let verifier = hash_passcode_verifier("StrongPass#2026", &salt1);
        assert!(verifier.starts_with("v2:"));
        assert!(verify_passcode("StrongPass#2026", &salt1, &verifier));
        assert!(!verify_passcode("0000", &salt1, &verifier));

        let key = derive_key_for_verifier("StrongPass#2026", &salt1, Some(&verifier));
        let secret = br#"{"home_dc_id":2,"auth_key":"secret_mtproto_session"}"#;
        let enc1 = encrypt_bytes(secret, &key).unwrap();
        let enc2 = encrypt_bytes(secret, &key).unwrap();
        assert!(is_encrypted_blob(&enc1));
        assert_ne!(enc1, enc2, "CSPRNG nonces must never repeat for identical plaintext");

        let dec = decrypt_bytes(&enc1, &key).unwrap();
        assert_eq!(dec, secret);

        let wrong_key = derive_key("9999", &salt1);
        assert!(decrypt_bytes(&enc1, &wrong_key).is_err());

        // Encrypted secret string roundtrip (e.g. SOCKS5 proxy password)
        let enc_pw = encrypt_secret_string("my_proxy_pass", &key).unwrap();
        assert!(enc_pw.starts_with("ORGENC01:"));
        assert_eq!(decrypt_secret_string(&enc_pw, &key).unwrap(), "my_proxy_pass");
    }

    #[test]
    fn legacy_v1_verifier_remains_compatible() {
        let salt = generate_salt();
        let legacy_v = hash_passcode_verifier_legacy_v1("2580", &salt);
        assert!(!legacy_v.starts_with("v2:"));
        assert!(verify_passcode("2580", &salt, &legacy_v));
        assert!(!verify_passcode("9999", &salt, &legacy_v));
        let k1 = derive_key_for_verifier("2580", &salt, Some(&legacy_v));
        let k2 = derive_key_legacy_v1("2580", &salt);
        assert_eq!(k1, k2);
    }
}
