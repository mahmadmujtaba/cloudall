//! S3-compatible adapter (AWS, MinIO, Ceph, Garage, ...).
//!
//! Not yet implemented — see `docs/TECHNICAL_DESIGN.md` §7.2 for the
//! required behavior (SigV4, multipart uploads, ETag/checksum handling).

use async_trait::async_trait;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteInfo};

#[derive(Debug, Default)]
pub struct S3Provider;

#[async_trait]
impl CloudProvider for S3Provider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::S3
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            resumable_upload: true,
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
            "s3 adapter is not implemented yet",
        ))
    }
}
