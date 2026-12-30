//! Google Drive adapter (Personal & Shared Drives).
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (changes.list delta, shared drives, Docs export rules).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct GdriveProvider;

#[async_trait]
impl CloudProvider for GdriveProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gdrive
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            delta_feed: true,
            atomic_rename: true,
            resumable_upload: true,
            range_download: true,
            trash: true,
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::Md5
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "gdrive adapter is not implemented yet",
        ))
    }
}
