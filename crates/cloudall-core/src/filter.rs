//! `.cloudallignore` parsing, filters, and sync-mode evaluation.
//!
//! Planned contents (technical design §6.9):
//! - gitignore-style glob compiler (negation, directory-only, `**`);
//! - size and regex filters;
//! - per-pair mode suppression rules.
