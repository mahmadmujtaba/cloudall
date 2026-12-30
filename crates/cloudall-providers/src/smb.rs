//! SMB / Samba adapter.
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (SMB 3.x signing/encryption, case-insensitive paths).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct SmbProvider;

#[async_trait]
impl CloudProvider for SmbProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Smb
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            atomic_rename: true,
            range_download: true,
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::MtimeSizeOnly
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "smb adapter is not implemented yet",
        ))
    }
}
