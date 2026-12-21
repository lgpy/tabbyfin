//! Release-version comparison shared by every shell's update check.
//!
//! Networking, settings, and presentation stay in the shells; this module only decides whether
//! a release tag is newer than the running build.

/// Whether release `tag` (e.g. `v0.2.0`) is newer than `current` (e.g. `0.1.0`). A pre-release
/// (`0.2.0-rc.1`) is older than its release. Tags that aren't versions are never newer.
pub fn is_newer(tag: &str, current: &str) -> bool {
    match (parse(tag), parse(current)) {
        (Some(tag), Some(current)) => tag > current,
        _ => false,
    }
}

/// `(major, minor, patch, is_release)`, ordered so that a release follows its pre-releases.
fn parse(version: &str) -> Option<(u64, u64, u64, bool)> {
    let version = version.trim().trim_start_matches('v');
    let (numbers, pre) = match version.split_once('-') {
        Some((numbers, pre)) => (numbers, Some(pre)),
        None => (version, None),
    };
    let mut parts = numbers.split('.').map(|part| part.parse::<u64>().ok());
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?);
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre.is_none()))
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions_compare_like_semver() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(is_newer("v0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("v0.2.0-rc.1", "0.2.0"));
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }
}
