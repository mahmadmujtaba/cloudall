//! Streaming multi-hash hashing and chunk digests.
//!
//! Planned contents (technical design §6.7):
//! - canonical `sha256:<hex>` content hashing;
//! - provider-native hashes (MD5, QuickXorHash, ETag handling);
//! - chunk records for resumable transfers and verification.
