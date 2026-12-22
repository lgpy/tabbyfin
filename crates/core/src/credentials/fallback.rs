//! File fallback for access tokens, for shells where no OS credential store is available (for
//! example WSL or a minimal Linux session without a Secret Service daemon). Tokens live under
//! `tokens/` in the config directory, in files only the current user can read on Unix.

use std::path::{Path, PathBuf};

use anyhow::Context;

/// Maps an account name to its fallback file under `tokens/`: `/`, `\`, and `:` become `_`, so an
/// account name can't escape the directory or collide with another account's file.
pub fn fallback_path_in(config_dir: &Path, account: &str) -> PathBuf {
    let file = account.replace(['/', '\\', ':'], "_");
    config_dir.join("tokens").join(file)
}

/// Reads a fallback token file, trimming surrounding whitespace; a missing or blank file means no
/// token.
pub fn read_fallback(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
}

/// Writes a token file only the current user can read: the parent directory is created, and on
/// Unix it is set to 0700 and the file to 0600.
pub fn write_private(path: &Path, contents: &str) -> anyhow::Result<()> {
    let dir = path.parent().context("token path has no parent")?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(contents.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, contents)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{fallback_path_in, read_fallback, write_private};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("tabbyfin-credentials-{}-{sequence}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn credential_names_and_fallback_paths_keep_their_persisted_format() {
        let config = Path::new("config");
        assert_eq!(
            fallback_path_in(config, "server/user:name\\part"),
            config.join("tokens").join("server_user_name_part")
        );
    }

    #[test]
    fn private_fallback_files_round_trip_and_filter_blank_tokens() {
        let temp = TempDir::new();
        let path = temp.0.join("tokens").join("account");
        write_private(&path, "  secret\n").unwrap();
        assert_eq!(read_fallback(&path).as_deref(), Some("secret"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(
                std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }

        write_private(&path, " \n").unwrap();
        assert!(read_fallback(&path).is_none());
    }

    /// The legacy token files, captured from the app's fallback path (crates/app/src/
    /// credentials.rs): `raw_store` writes the token as the server gave it through
    /// `write_private` — no newline — and `raw_load` reads it back through `read_fallback`,
    /// which trims. The token bytes are the `AccessToken` of the jellyfin 12.2
    /// `authenticate.json` fixture; the padded and blank files are the shapes this module's
    /// own format test above writes (`"  secret\n"`, `" \n"`).
    const LEGACY_TOKEN: &[u8] = include_bytes!("../../tests/fixtures/legacy-tokens/server_user");
    const LEGACY_PADDED_TOKEN: &[u8] = include_bytes!("../../tests/fixtures/legacy-tokens/padded_account");
    const LEGACY_PADDED_TOKEN_REWRITTEN: &[u8] =
        include_bytes!("../../tests/fixtures/legacy-tokens/padded_account.rewritten");
    const LEGACY_BLANK_TOKEN: &[u8] = include_bytes!("../../tests/fixtures/legacy-tokens/blank_account");

    #[test]
    fn legacy_token_files_round_trip_through_the_fallback() {
        let temp = TempDir::new();
        // The account key's file, as `fallback_path_in` maps it (`/` becomes `_`).
        let path = fallback_path_in(&temp.0, "server/user");
        assert_eq!(path, temp.0.join("tokens").join("server_user"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, LEGACY_TOKEN).unwrap();

        // The token as the server gave it reads back unchanged and re-writes byte-identically.
        let token = read_fallback(&path).expect("the legacy token");
        assert_eq!(token.as_bytes(), LEGACY_TOKEN, "no newline was ever added");
        write_private(&path, &token).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), LEGACY_TOKEN, "byte-identical");

        // A file with surrounding whitespace and a trailing newline still reads, trimmed;
        // writing the token back drops the whitespace. The exact output bytes are pinned —
        // the normalization is asserted, not hidden.
        let padded = temp.0.join("tokens").join("padded_account");
        std::fs::write(&padded, LEGACY_PADDED_TOKEN).unwrap();
        assert_eq!(read_fallback(&padded).as_deref(), Some("secret"));
        write_private(&padded, "secret").unwrap();
        assert_eq!(std::fs::read(&padded).unwrap(), LEGACY_PADDED_TOKEN_REWRITTEN);

        // A blank file means no token.
        let blank = temp.0.join("tokens").join("blank_account");
        std::fs::write(&blank, LEGACY_BLANK_TOKEN).unwrap();
        assert!(read_fallback(&blank).is_none());
    }
}
