//! Write-ahead file operation helpers.
//!
//! Planned contents (technical design §6.7):
//! - temp-file write, `fsync`, hash verification, atomic rename commit;
//! - Windows `ReplaceFile`/`MoveFileEx` equivalents;
//! - staging cleanup on startup.
