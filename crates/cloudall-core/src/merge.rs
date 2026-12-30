//! Three-way merge decisions (technical design §6.4).

/// Observed state of a file on one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    pub size: u64,
    pub hash: String,
}

impl FileState {
    pub fn new(size: u64, hash: impl Into<String>) -> Self {
        Self {
            size,
            hash: hash.into(),
        }
    }
}

/// Action selected by the three-way merge table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Noop,
    UploadNew,
    DownloadNew,
    UploadUpdate,
    DownloadUpdate,
    Adopt,
    ConflictContent,
    DeleteRemote,
    DeleteLocal,
    /// Local was deleted while remote changed: restore remote locally.
    RestoreRemote,
    /// Remote was deleted while local changed: re-upload local.
    ReuploadLocal,
    DropBase,
}

/// Decides what to do for one relative path given base, local, and remote
/// observations. `None` means absent on that side.
pub fn decide(
    base: Option<&FileState>,
    local: Option<&FileState>,
    remote: Option<&FileState>,
) -> Decision {
    match (base, local, remote) {
        (None, None, None) => Decision::Noop,
        (None, Some(_), None) => Decision::UploadNew,
        (None, None, Some(_)) => Decision::DownloadNew,
        (None, Some(local), Some(remote)) => {
            if local.hash == remote.hash {
                Decision::Adopt
            } else {
                Decision::ConflictContent
            }
        }
        (Some(base), Some(local), Some(remote)) => {
            let local_changed = local.hash != base.hash;
            let remote_changed = remote.hash != base.hash;
            match (local_changed, remote_changed) {
                (false, false) => Decision::Noop,
                (true, false) => Decision::UploadUpdate,
                (false, true) => Decision::DownloadUpdate,
                (true, true) if local.hash == remote.hash => Decision::Adopt,
                (true, true) => Decision::ConflictContent,
            }
        }
        (Some(base), None, Some(remote)) => {
            if remote.hash == base.hash {
                Decision::DeleteRemote
            } else {
                Decision::RestoreRemote
            }
        }
        (Some(base), Some(local), None) => {
            if local.hash == base.hash {
                Decision::DeleteLocal
            } else {
                Decision::ReuploadLocal
            }
        }
        (Some(_), None, None) => Decision::DropBase,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(hash: &str) -> FileState {
        FileState::new(1, hash)
    }

    #[test]
    fn new_files_upload_or_download() {
        let local = st("a");
        let remote = st("b");
        assert_eq!(decide(None, Some(&local), None), Decision::UploadNew);
        assert_eq!(decide(None, None, Some(&remote)), Decision::DownloadNew);
        assert_eq!(decide(None, Some(&local), Some(&local)), Decision::Adopt);
        assert_eq!(
            decide(None, Some(&local), Some(&remote)),
            Decision::ConflictContent
        );
    }

    #[test]
    fn updates_follow_the_changed_side() {
        let base = st("base");
        let local = st("local");
        let remote = st("remote");
        assert_eq!(
            decide(Some(&base), Some(&base), Some(&base)),
            Decision::Noop
        );
        assert_eq!(
            decide(Some(&base), Some(&local), Some(&base)),
            Decision::UploadUpdate
        );
        assert_eq!(
            decide(Some(&base), Some(&base), Some(&remote)),
            Decision::DownloadUpdate
        );
        assert_eq!(
            decide(Some(&base), Some(&local), Some(&local)),
            Decision::Adopt
        );
        assert_eq!(
            decide(Some(&base), Some(&local), Some(&remote)),
            Decision::ConflictContent
        );
    }

    #[test]
    fn deletes_and_modify_conflicts() {
        let base = st("base");
        let local = st("local");
        let remote = st("remote");
        assert_eq!(
            decide(Some(&base), None, Some(&base)),
            Decision::DeleteRemote
        );
        assert_eq!(
            decide(Some(&base), None, Some(&remote)),
            Decision::RestoreRemote
        );
        assert_eq!(
            decide(Some(&base), Some(&base), None),
            Decision::DeleteLocal
        );
        assert_eq!(
            decide(Some(&base), Some(&local), None),
            Decision::ReuploadLocal
        );
        assert_eq!(decide(Some(&base), None, None), Decision::DropBase);
    }
}
