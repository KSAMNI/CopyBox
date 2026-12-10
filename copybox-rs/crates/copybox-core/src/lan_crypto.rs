//! Hashing helpers shared by the clipboard pipeline and the UI.
//!
//! The former LAN-transfer crypto (AES-256-GCM peer packets, session tokens,
//! constant-time comparison) was removed together with LAN sync; only the
//! content hash is still required.

use sha2::{Digest, Sha256};

/// Lowercase hex SHA-256 of `bytes` — used as the clipboard dedup / identity hash.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sha256_hex_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Stable, lowercase and deterministic for non-ASCII content too.
        let text = "来自手机的测试文本";
        let hash = sha256_hex(text.as_bytes());
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, hash.to_ascii_lowercase());
        assert_eq!(hash, sha256_hex(text.as_bytes()));
        assert_ne!(hash, sha256_hex(b"other"));
    }
}
