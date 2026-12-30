//! Provider error taxonomy shared with the retry engine.

use std::fmt;

/// Failure classification driving retry and pause decisions
/// (technical design §6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClass {
    Transient,
    RateLimited,
    AuthRequired,
    Forbidden,
    NotFound,
    Conflict,
    Local,
    Unsupported,
    Protocol,
}

/// Error returned by a [`crate::CloudProvider`] operation.
#[derive(Debug, Clone)]
pub struct ProviderError {
    pub class: ErrorClass,
    pub message: String,
}

impl ProviderError {
    pub fn new(class: ErrorClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.class, self.message)
    }
}

impl std::error::Error for ProviderError {}
