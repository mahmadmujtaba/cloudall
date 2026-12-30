//! FTP / FTPS adapter (explicit TLS default).
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (FTPS, MLSD, passive mode, UTF8).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct FtpProvider;

#[async_trait]
impl CloudProvider for FtpProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Ftp
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            atomic_rename: true,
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
            "ftp adapter is not implemented yet",
        ))
    }
}
