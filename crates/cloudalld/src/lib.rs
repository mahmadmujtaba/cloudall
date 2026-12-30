//! CloudAll headless sync daemon and embedded REST service.

#![forbid(unsafe_code)]

pub mod auth;
pub mod config;
pub mod daemon;
pub mod db;
pub mod engine;
pub mod secrets;

pub use config::{Config, DaemonConfig, PairConfig, Paths, RemoteConfig};
pub use daemon::{run_until_shutdown, RunningDaemon};
