//! Three-way merge decision logic and rename/move detection.
//!
//! Planned contents (technical design §6.4–§6.5):
//! - decision table over (base, local, remote) observations;
//! - rename/move pre-pass correlating inode, remote id, and content hash;
//! - conflict materialization planning.
