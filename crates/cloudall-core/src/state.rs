//! SQLite (WAL) base-state and control-plane repositories.
//!
//! Planned contents (technical design §5.3–§5.5):
//! - migration runner for `state.db` and per-pair databases;
//! - typed accessors for nodes, outbox, transfers, conflicts, and events;
//! - base-state advance transactions with the crash-safety invariants.
