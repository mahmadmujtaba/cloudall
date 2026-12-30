//! CloudAll headless sync daemon and embedded REST service.

#![forbid(unsafe_code)]

pub mod config;
pub mod daemon;
pub mod db;
pub mod engine;

pub use config::{Config, DaemonConfig, PairConfig, Paths, RemoteConfig};
pub use daemon::{run_until_shutdown, RunningDaemon};
