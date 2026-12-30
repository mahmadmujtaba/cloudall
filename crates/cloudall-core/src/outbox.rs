//! Durable intent outbox.
//!
//! Planned contents (technical design §6.2, §6.7):
//! - intent records persisted before any side effect;
//! - retry classification and jittered backoff scheduling;
//! - replay/resume logic for restarts.
