//! Pure image-cache naming and load policy.
//!
//! Shells own cache directories, filesystem and network I/O, decoding, textures, and task
//! scheduling. This module owns compatible path names, retry delays, and queue freshness.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jellyfin::ImageRequest;

/// A queued image not asked for within this of the newest request has scrolled out of view.
/// Shells ask for visible images each frame and inspect the queue after that frame, so this only
/// has to cover one frame's own rendering.
const STALE: Duration = Duration::from_millis(50);

/// The wait before a failed image is asked for again: 30 s, doubling per repeated failure up to
/// 4 minutes, so a passing outage heals but an image the server doesn't have isn't requested on
/// every scroll.
pub fn retry_after(failures: u32) -> Duration {
    Duration::from_secs(30 << failures.saturating_sub(1).min(3))
}

/// Takes the most recently wanted entry off the queue, unless it's stale: then it and the rest
/// (older still) come off as stale instead.
pub fn next_load<K: Hash + Eq + Clone>(queue: &mut HashMap<K, Instant>, newest: Instant) -> (Option<K>, Vec<K>) {
    let Some((key, wanted)) = queue
        .iter()
        .max_by_key(|(_, wanted)| **wanted)
        .map(|(k, w)| (k.clone(), *w))
    else {
        return (None, Vec::new());
    };
    if newest.checked_sub(STALE).is_some_and(|before| wanted < before) {
        return (None, std::mem::take(queue).into_keys().collect());
    }
    queue.remove(&key);
    (Some(key), Vec::new())
}

/// The longest id or tag kept in a file name; real ones are 32 hex digits.
const NAME_PART_MAX: usize = 64;

/// A stable FNV-1a hash of a whole value, so distinct long or sanitized ids and tags that share
/// a prefix still get different cache files.
fn hash_part(value: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A server's id or tag as one safe piece of a file name. The server controls both, so a
/// `../` or a drive letter in one must not reach outside the cache folder: only ASCII letters,
/// digits and `-` stay (real ids and tags are hex), no dots either since `..` names the parent.
/// A short value that is already safe keeps its own name (so existing cache files stay found);
/// anything sanitized or longer is shortened and gets a hash of the full original value, so two
/// distinct values don't collide just because they share their first characters.
fn name_part(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    if value.len() <= NAME_PART_MAX && clean == value {
        return clean;
    }
    const HASH_DIGITS: usize = 16;
    let prefix_len = NAME_PART_MAX - HASH_DIGITS - 1;
    let prefix: String = clean.chars().take(prefix_len).collect();
    format!("{prefix}-{:016x}", hash_part(value))
}

/// The image tag changes whenever the image does, so it's part of the file name and stale
/// entries are simply never read again. The result is always `dir/<shard>/<name>`.
pub fn cache_path(dir: &Path, req: &ImageRequest) -> PathBuf {
    let id = name_part(&req.item_id);
    let tag = req.tag.as_deref().map_or_else(|| "none".to_owned(), name_part);
    let shard = id.get(..2).unwrap_or("xx");
    let name = format!(
        "{}-{}-{}-{}-{}x{}",
        id,
        req.image_type.as_str().unwrap_or("Other"),
        req.index.unwrap_or(0),
        tag,
        req.fill_width.unwrap_or(0),
        req.fill_height.unwrap_or(0),
    );
    dir.join(shard).join(name)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use jellyfin::ImageRequest;
    use jellyfin::models::ImageType;

    use super::{STALE, cache_path, next_load, retry_after};

    fn request(item_id: &str) -> ImageRequest {
        ImageRequest::new(item_id, ImageType::Primary, Some("tag".into()))
    }

    /// The folders and file under `dir` that `cache_path` names.
    fn parts_below(dir: &std::path::Path, req: &ImageRequest) -> Vec<String> {
        let path = cache_path(dir, req);
        let rest = path.strip_prefix(dir).expect("the path is inside the cache folder");
        rest.components()
            .map(|c| {
                assert!(
                    matches!(c, std::path::Component::Normal(_)),
                    "{c:?} is not a plain name"
                );
                c.as_os_str().to_string_lossy().into_owned()
            })
            .collect()
    }

    /// Exactly two plain names below `dir`: a shard folder and the file.
    fn assert_contained(dir: &std::path::Path, req: &ImageRequest) {
        let parts = parts_below(dir, req);
        assert_eq!(parts.len(), 2, "{req:?} gave {parts:?}");
        for part in parts {
            assert!(part != ".." && part != ".", "{part:?}");
            assert!(!part.contains(['/', '\\', ':']), "{part:?}");
        }
    }

    #[test]
    fn hostile_ids_and_tags_stay_inside_the_cache_folder() {
        let dir = std::path::Path::new("cache-root");
        let long = "a".repeat(10_000);
        for id in [
            "../../x",
            "..",
            "/etc/x",
            "C:\\Windows\\x",
            "\\\\server\\share\\x",
            "",
            "a",
            "\u{e9}\u{4e2d}\u{6587}",
            long.as_str(),
        ] {
            assert_contained(dir, &request(id));
        }
        for tag in ["../..", "a:b?c*", "a/b", "a\\b", ""] {
            let req = ImageRequest::new("0123456789abcdef", ImageType::Primary, Some(tag.into()));
            assert_contained(dir, &req);
        }
        let name = parts_below(dir, &request(&long)).pop().expect("a name");
        assert!(name.len() < 200, "a huge id gave a {} character name", name.len());
    }

    #[test]
    fn long_and_sanitized_ids_do_not_collide_after_truncation() {
        let dir = std::path::Path::new("cache-root");
        let req = |id: &str| ImageRequest::new(id, ImageType::Primary, Some("tag".into()));
        let long_a = format!("{}a", "a".repeat(64));
        let long_b = format!("{}b", "a".repeat(64));
        assert_ne!(cache_path(dir, &req(&long_a)), cache_path(dir, &req(&long_b)));
        assert_ne!(cache_path(dir, &req("a/b")), cache_path(dir, &req("a_b")));
        assert_ne!(cache_path(dir, &req("a/b")), cache_path(dir, &req("a\\b")));
        let tag = |tag: &str| ImageRequest::new("0123", ImageType::Primary, Some(tag.into()));
        let tag_a = format!("{}a", "t".repeat(64));
        let tag_b = format!("{}b", "t".repeat(64));
        assert_ne!(cache_path(dir, &tag(&tag_a)), cache_path(dir, &tag(&tag_b)));
        let name = parts_below(dir, &req(&long_a)).pop().expect("a name");
        assert!(name.len() < 200, "a long id gave a {} character name", name.len());
    }

    #[test]
    fn a_well_formed_request_keeps_its_old_path() {
        let id = "0123456789abcdef0123456789abcdef";
        let tag = "fedcba9876543210fedcba9876543210";
        let req = ImageRequest::new(id, ImageType::Primary, Some(tag.into())).fill_width(320);
        let parts = parts_below(std::path::Path::new("cache-root"), &req);
        assert_eq!(parts[0], "01");
        assert_eq!(
            parts[1],
            "0123456789abcdef0123456789abcdef-Primary-0-fedcba9876543210fedcba9876543210-320x0"
        );
    }

    #[test]
    fn requests_that_differ_get_different_paths() {
        let dir = std::path::Path::new("cache-root");
        let base = ImageRequest::new("0123", ImageType::Primary, Some("aaaa".into())).fill_width(100);
        let mut other_tag = base.clone();
        other_tag.tag = Some("bbbb".into());
        let other_width = base.clone().fill_width(200);
        assert_ne!(cache_path(dir, &base), cache_path(dir, &other_tag));
        assert_ne!(cache_path(dir, &base), cache_path(dir, &other_width));
    }

    #[test]
    fn request_defaults_and_image_fields_are_pinned() {
        let dir = std::path::Path::new("cache-root");
        let base = ImageRequest::new("0123", ImageType::Primary, None);
        let parts = parts_below(dir, &base);
        assert_eq!(parts[0], "01");
        assert_eq!(parts[1], "0123-Primary-0-none-0x0");

        let mut other = base;
        other.image_type = ImageType::Backdrop;
        other.index = Some(2);
        let other = other.fill_width(320).fill_height(180);
        let parts = parts_below(dir, &other);
        assert_eq!(parts[0], "01");
        assert_eq!(parts[1], "0123-Backdrop-2-none-320x180");
    }

    #[test]
    fn retry_backoff_doubles_up_to_its_cap() {
        assert_eq!(retry_after(0), Duration::from_secs(30));
        assert_eq!(retry_after(1), Duration::from_secs(30));
        assert_eq!(retry_after(2), Duration::from_secs(60));
        assert_eq!(retry_after(3), Duration::from_secs(120));
        assert_eq!(retry_after(4), Duration::from_secs(240));
        assert_eq!(retry_after(40), Duration::from_secs(240));
        assert_eq!(retry_after(u32::MAX), Duration::from_secs(240));
    }

    #[test]
    fn the_most_recently_wanted_image_loads_first() {
        let now = Instant::now();
        let mut queue = HashMap::from([("old", now - Duration::from_millis(10)), ("new", now)]);
        assert_eq!(next_load(&mut queue, now), (Some("new"), vec![]));
        assert_eq!(next_load(&mut queue, now), (Some("old"), vec![]));
        assert_eq!(next_load(&mut queue, now), (None, vec![]));
    }

    #[test]
    fn images_scrolled_past_are_dropped_unloaded() {
        let now = Instant::now();
        let long_ago = now - STALE * 4;
        let mut queue = HashMap::from([("a", long_ago), ("b", long_ago - STALE)]);
        let (next, mut stale) = next_load(&mut queue, now);
        stale.sort();
        assert_eq!((next, stale), (None, vec!["a", "b"]));
        assert!(queue.is_empty());
    }
}
