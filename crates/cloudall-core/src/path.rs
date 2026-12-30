//! Path normalization and platform case/collision rules.
//!
//! Planned contents (technical design §7.5):
//! - internal relative-path representation (forward slashes, UTF-8);
//! - provider constraint checks (forbidden chars, max path length);
//! - case-insensitive filesystem collision detection.
