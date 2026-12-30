//! OneDrive / Microsoft 365 adapter (Personal, Business, SharePoint).
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (Graph delta, QuickXorHash, path quirks).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct OnedriveProvider;

#[async_trait]
impl CloudProvider for OnedriveProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Onedrive
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            delta_feed: true,
            atomic_rename: true,
            resumable_upload: true,
            range_download: true,
            trash: true,
            forbidden_chars: "\"*:<>?/\\|",
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::QuickXor
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "onedrive adapter is not implemented yet",
        ))
    }
}
