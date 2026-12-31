//! Pure byte-level codec for the Keystore ciphertext blobs.
//!
//! Everything here is target-independent and host-tested: the Android backend
//! (`android` module) is a thin JNI shell around these functions. The stored
//! blob layout is `base64(iv || ciphertext || tag)`:
//!
//! - `iv` — the 12-byte GCM nonce, freshly random per encryption (from
//!   `Cipher.getIV()` after an encrypt-mode init);
//! - `ciphertext || tag` — what `Cipher.doFinal()` returns for GCM (the
//!   16-byte authentication tag is appended by the provider).
//!
//! Base64 (standard alphabet, with padding) keeps the blob a plain String so
//! it can live in a SharedPreferences entry; no byte arrays cross JNI as
//! strings.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::hybrid::StoreError;

/// GCM nonce length in bytes (the NIST SP 800-38D recommended 96-bit IV).
pub(crate) const GCM_IV_LEN: usize = 12;
/// GCM authentication tag length in bytes (128 bits).
pub(crate) const GCM_TAG_LEN: usize = 16;

/// The Android Keystore alias for one account's key: `{service}/{account}`.
///
/// The account key is core's `config::account_key` (`"{server_id}/{user_id}"`),
/// passed through unchanged — Keystore aliases are arbitrary strings, so
/// unlike file names they need no sanitization. The mapping is part of the
/// persisted format and stays pinned by a test.
pub(crate) fn keystore_alias(service: &str, account: &str) -> String {
    format!("{service}/{account}")
}

/// Packs `iv || ciphertext||tag` into the stored blob bytes.
pub(crate) fn pack_blob(iv: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(iv.len() + ciphertext.len());
    blob.extend_from_slice(iv);
    blob.extend_from_slice(ciphertext);
    blob
}

/// Splits a stored blob back into `(iv, ciphertext||tag)`, validating the
/// minimum GCM shape (12-byte IV + at least the 16-byte tag).
pub(crate) fn unpack_blob(blob: &[u8]) -> Result<(&[u8], &[u8]), StoreError> {
    if blob.len() < GCM_IV_LEN + GCM_TAG_LEN {
        return Err(StoreError::Codec("blob-too-short"));
    }
    Ok(blob.split_at(GCM_IV_LEN))
}

/// Base64-encodes a stored blob for its SharedPreferences string entry.
pub(crate) fn encode_blob(blob: &[u8]) -> String {
    STANDARD.encode(blob)
}

/// Decodes a SharedPreferences string back into blob bytes.
pub(crate) fn decode_blob(encoded: &str) -> Result<Vec<u8>, StoreError> {
    STANDARD
        .decode(encoded)
        .map_err(|_| StoreError::Codec("invalid-base64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keystore_alias_keeps_its_persisted_format() {
        assert_eq!(keystore_alias("tabbyfin", "server/user"), "tabbyfin/server/user");
        // Account keys carry URL punctuation; aliases pass it through
        // unchanged (no file-name sanitization applies to Keystore aliases).
        assert_eq!(
            keystore_alias("tabbyfin", "http://10.0.2.2:8096/dev"),
            "tabbyfin/http://10.0.2.2:8096/dev"
        );
    }

    #[test]
    fn blobs_round_trip_through_pack_and_unpack() {
        let iv = [0xA5; GCM_IV_LEN];
        let ciphertext = [0x5A; 64];
        let blob = pack_blob(&iv, &ciphertext);
        assert_eq!(blob.len(), GCM_IV_LEN + 64);

        let (unpacked_iv, unpacked_ct) = unpack_blob(&blob).unwrap();
        assert_eq!(unpacked_iv, &iv);
        assert_eq!(unpacked_ct, &ciphertext);
    }

    #[test]
    fn unpack_rejects_blobs_too_short_for_gcm() {
        assert!(unpack_blob(&[]).is_err());
        assert!(unpack_blob(&[0u8; GCM_IV_LEN]).is_err());
        assert!(unpack_blob(&[0u8; GCM_IV_LEN + GCM_TAG_LEN - 1]).is_err());
        // Exactly IV + tag is the smallest valid shape.
        assert!(unpack_blob(&[0u8; GCM_IV_LEN + GCM_TAG_LEN]).is_ok());
    }

    #[test]
    fn base64_matches_the_rfc_4648_vectors() {
        // RFC 4648 §10 test vectors (standard alphabet, with padding).
        let vectors: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ];
        for (raw, encoded) in vectors {
            assert_eq!(encode_blob(raw), *encoded);
            assert_eq!(decode_blob(encoded).unwrap(), *raw);
        }
    }

    #[test]
    fn base64_round_trips_every_length_and_rejects_garbage() {
        for len in 0..64usize {
            let blob: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(decode_blob(&encode_blob(&blob)).unwrap(), blob);
        }
        assert!(decode_blob("!!!").is_err());
        assert!(decode_blob("Zg").is_err()); // missing padding
        assert!(decode_blob("Zg==Zg==").is_err()); // trailing data after padding
    }

    #[test]
    fn a_full_blob_round_trips_through_the_string_form() {
        let iv = [0x11; GCM_IV_LEN];
        let ciphertext = [0x22; GCM_TAG_LEN + 32];
        let encoded = encode_blob(&pack_blob(&iv, &ciphertext));
        let blob = decode_blob(&encoded).unwrap();
        let (unpacked_iv, unpacked_ct) = unpack_blob(&blob).unwrap();
        assert_eq!(unpacked_iv, &iv);
        assert_eq!(unpacked_ct, &ciphertext);
    }
}
