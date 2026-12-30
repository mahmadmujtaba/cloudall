//! WebDAV adapter (Nextcloud / ownCloud and compatible servers).
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (PROPFIND multistatus, ETag/If-Match handling).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct WebdavProvider;

#[async_trait]
impl CloudProvider for WebdavProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Webdav
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            atomic_rename: true,
            range_download: true,
            case_sensitive: true,
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::EtagOnly
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "webdav adapter is not implemented yet",
        ))
    }
}
