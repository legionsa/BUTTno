use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;
use rand::rngs::OsRng;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const PREFIX: &str = "enc:v1:";

pub fn key_path_for_config(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("credentials.key")
}

fn load_or_create_key(key_path: &Path) -> Result<[u8; 32]> {
    if let Ok(bytes) = fs::read(key_path) {
        if bytes.len() != 32 {
            bail!(
                "credential key {} must contain exactly 32 bytes",
                key_path.display()
            );
        }
        let mut key = [0_u8; 32];
        key.copy_from_slice(&bytes);
        return Ok(key);
    }
    if let Some(parent) = key_path.parent() {
        fs::create_dir_all(parent).context("create credential key directory")?;
    }
    let mut key = [0_u8; 32];
    OsRng.fill_bytes(&mut key);
    let write_result = {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(key_path).and_then(|mut file| {
            file.write_all(&key)?;
            file.sync_all().ok();
            Ok(())
        })
    };
    match write_result {
        Ok(()) => Ok(key),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let bytes = fs::read(key_path).context("read credential key")?;
            if bytes.len() != 32 {
                bail!(
                    "credential key {} must contain exactly 32 bytes",
                    key_path.display()
                );
            }
            let mut existing = [0_u8; 32];
            existing.copy_from_slice(&bytes);
            Ok(existing)
        }
        Err(error) => Err(error).context("create credential key"),
    }
}

pub fn encrypt_secret(value: &str, key_path: &Path) -> Result<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let key = load_or_create_key(key_path)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
    let mut nonce_bytes = [0_u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), value.as_bytes())
        .map_err(|_| anyhow!("encrypt credential"))?;
    let mut combined = Vec::with_capacity(nonce_bytes.len() + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("{PREFIX}{}", STANDARD.encode(combined)))
}

pub fn decrypt_secret(value: &str, key_path: &Path) -> Result<String> {
    let Some(encoded) = value.strip_prefix(PREFIX) else {
        return Ok(value.to_string());
    };
    let combined = STANDARD
        .decode(encoded)
        .context("decode encrypted credential")?;
    if combined.len() < 12 {
        bail!("encrypted credential is truncated");
    }
    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let key = load_or_create_key(key_path)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| anyhow!("decrypt credential failed"))?;
    String::from_utf8(plaintext).context("credential is not UTF-8")
}

pub fn decrypt_in_place(value: &mut String, key_path: &Path, label: &str) {
    if value.is_empty() {
        return;
    }
    match decrypt_secret(value, key_path) {
        Ok(plain) => *value = plain,
        Err(error) => {
            eprintln!("BUTTno: could not decrypt {label}: {error}");
            value.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_key_path() -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "buttno-credential-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).expect("create temp dir");
        directory.join("credentials.key")
    }

    #[test]
    fn encrypts_and_decrypts_round_trip() {
        let key_path = temp_key_path();
        let encrypted = encrypt_secret("s3cret value", &key_path).expect("encrypt");
        assert!(encrypted.starts_with(PREFIX));
        assert!(!encrypted.contains("s3cret"));
        let decrypted = decrypt_secret(&encrypted, &key_path).expect("decrypt");
        assert_eq!(decrypted, "s3cret value");
        assert_eq!(encrypt_secret("", &key_path).expect("empty"), "");
        assert_eq!(
            decrypt_secret("legacy plain", &key_path).expect("legacy"),
            "legacy plain"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&key_path)
                .expect("key metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(key_path.parent().expect("parent"));
    }

    #[test]
    fn wrong_key_or_corruption_fails() {
        let key_path = temp_key_path();
        let encrypted = encrypt_secret("value", &key_path).expect("encrypt");
        fs::write(&key_path, [7_u8; 32]).expect("replace key");
        assert!(decrypt_secret(&encrypted, &key_path).is_err());
        let _ = fs::remove_dir_all(key_path.parent().expect("parent"));
    }
}
