//! SFTP / SSH adapter.
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (known_hosts pinning, keys/agent, atomic rename).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct SftpProvider;

#[async_trait]
impl CloudProvider for SftpProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Sftp
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            atomic_rename: true,
            resumable_upload: true,
            range_download: true,
            case_sensitive: true,
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::MtimeSizeOnly
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "sftp adapter is not implemented yet",
        ))
    }
}
