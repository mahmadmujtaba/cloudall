//! Internal relative-path normalization.

/// Normalizes a path to forward slashes with no leading/trailing slash and no
/// empty or `.` components. `..` components are dropped so callers cannot
/// escape the configured root.
pub fn normalize_rel(raw: &str) -> String {
    raw.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != "." && *part != "..")
        .collect::<Vec<_>>()
        .join("/")
}

/// Joins a remote root prefix with a normalized relative path.
pub fn remote_key(remote_root: &str, rel_path: &str) -> String {
    let root = normalize_rel(remote_root);
    let rel = normalize_rel(rel_path);
    match (root.is_empty(), rel.is_empty()) {
        (true, true) => String::new(),
        (true, false) => rel,
        (false, true) => root,
        (false, false) => format!("{root}/{rel}"),
    }
}

/// Materializes a conflict-copy filename beside the original path.
pub fn conflict_copy_path(rel_path: &str, hostname: &str, stamp: &str) -> String {
    let clean_host: String = hostname
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(32)
        .collect();
    let host = if clean_host.is_empty() {
        "host".to_owned()
    } else {
        clean_host
    };
    let (dir, name) = match rel_path.rsplit_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, rel_path),
    };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    let suffix = format!("conflict-{host}-{stamp}");
    let renamed = match ext {
        Some(ext) => format!("{stem}.{suffix}.{ext}"),
        None => format!("{stem}.{suffix}"),
    };
    match dir {
        Some(dir) => format!("{dir}/{renamed}"),
        None => renamed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_separators_and_dots() {
        assert_eq!(normalize_rel("\\a\\.\\b//c/"), "a/b/c");
        assert_eq!(normalize_rel("../etc/passwd"), "etc/passwd");
    }

    #[test]
    fn joins_remote_roots() {
        assert_eq!(
            remote_key("/CloudAll/", "Docs/plan.txt"),
            "CloudAll/Docs/plan.txt"
        );
        assert_eq!(remote_key("", "plan.txt"), "plan.txt");
    }

    #[test]
    fn builds_conflict_copy_names() {
        assert_eq!(
            conflict_copy_path("Docs/report.txt", "laptop!", "20261230T101500Z"),
            "Docs/report.conflict-laptop-20261230T101500Z.txt"
        );
    }
}
