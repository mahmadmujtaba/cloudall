//! Core data model, state, and reconciliation primitives for CloudAll.
//!
//! This crate is intentionally free of networking, OS keyring access, IPC, and
//! platform watchers so it can be tested entirely in memory.
//!
//! See `docs/TECHNICAL_DESIGN.md` for the design behind each module.

#![forbid(unsafe_code)]

pub mod filter;
pub mod hash;
pub mod journal;
pub mod merge;
pub mod model;
pub mod outbox;
pub mod path;
pub mod state;

pub use model::{ConflictPolicy, Node, NodeId, NodeKind, ProviderKind, SyncMode, SyncState};
