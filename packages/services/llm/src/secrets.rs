//! Secret resolution (native). Settings name a secret; the value comes, in
//! order, from:
//!
//! 1. `MOONKALE_SECRET_<NAME>` in the environment (name upper-cased, `-`→`_`),
//! 2. the classic variables for the well-known names (`ANTHROPIC_API_KEY`
//!    for `anthropic`, `OPENAI_API_KEY` for `openai`),
//! 3. `<config dir>/moonkale/secrets.json` (`{"name": "value"}`, mode 600),
//!    which the Settings panel writes.
//!
//! An OS keychain (`keyring`) is the intended next step; it needs a Secret
//! Service on Linux and is deliberately not a hard dependency yet.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `$XDG_CONFIG_HOME/moonkale` (or the platform equivalent).
pub fn config_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MOONKALE_CONFIG_DIR") {
        return Some(PathBuf::from(p));
    }
    dirs::config_dir().map(|d| d.join("moonkale"))
}

fn secrets_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("secrets.json"))
}

/// The secrets in `path`; none if there is no such file. A file that is
/// there but cannot be read is an error (#51): taken for empty, the next
/// [`store`] would drop every secret in it. The message has no content.
fn read(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e.kind())),
    };
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "{} is not a list of secrets (line {}); repair or remove it",
            path.display(),
            e.line()
        )
    })
}

fn read_file() -> BTreeMap<String, String> {
    let Some(path) = secrets_path() else {
        return BTreeMap::new();
    };
    read(&path).unwrap_or_else(|e| {
        tracing::warn!("{e}");
        BTreeMap::new()
    })
}

/// Replace `path` as a whole, readable by this user alone from the start.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    // A linked file (kept with other settings, say) stays a link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = path.with_file_name(format!(
        ".secrets.{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    // Left by a process that had the same id and did not finish.
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&tmp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

pub fn resolve(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let env_name = format!(
        "MOONKALE_SECRET_{}",
        name.to_ascii_uppercase().replace('-', "_")
    );
    if let Some(v) = var(&env_name) {
        return Some(v);
    }
    let classic = match name {
        "anthropic" => var("ANTHROPIC_API_KEY"),
        "openai" => var("OPENAI_API_KEY"),
        _ => None,
    };
    if classic.is_some() {
        return classic;
    }
    read_file().get(name).cloned()
}

/// Names known to the secrets file (never the values), for the panel.
pub fn stored_names() -> Vec<String> {
    read_file().keys().cloned().collect()
}

/// Write (or, with an empty value, remove) a secret in the secrets file.
pub fn store(name: &str, value: &str) -> Result<(), String> {
    let path = secrets_path().ok_or("no config directory on this platform")?;
    store_in(&path, name, value)
}

fn store_in(path: &Path, name: &str, value: &str) -> Result<(), String> {
    // Read, change, write: one at a time in this process.
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read(path)?;
    if value.is_empty() {
        map.remove(name);
    } else {
        map.insert(name.to_string(), value.to_string());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    replace(path, &json).map_err(|e| e.to_string())
}

/// Is a value available for `name` from any of the sources?
pub fn available(name: &str) -> bool {
    resolve(name).is_some()
}

#[cfg(test)]
mod file_tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir(name: &str) -> Dir {
        let dir =
            std::env::temp_dir().join(format!("moonkale-secrets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    #[test]
    fn a_broken_file_is_reported_and_not_overwritten() {
        let dir = dir("broken");
        let path = dir.0.join("secrets.json");
        for broken in ["{\"a\": \"hunter2\",", "[1]", "{\"a\": {\"b\": 1}}"] {
            std::fs::write(&path, broken).unwrap();
            let e = store_in(&path, "new", "value").unwrap_err();
            assert!(!e.contains("hunter2"), "{e}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        }
        // Not text at all.
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(store_in(&path, "new", "value").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
    }

    #[test]
    fn secrets_are_added_and_removed_and_nothing_is_left_behind() {
        let dir = dir("store");
        let path = dir.0.join("new/secrets.json");
        store_in(&path, "a", "1").unwrap();
        store_in(&path, "b", "2").unwrap();
        store_in(&path, "a", "").unwrap();
        assert_eq!(
            read(&path).unwrap(),
            BTreeMap::from([("b".to_string(), "2".to_string())])
        );
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn secrets_stored_at_once_are_all_kept() {
        let dir = dir("parallel");
        let path = dir.0.join("secrets.json");
        std::thread::scope(|s| {
            for i in 0..16 {
                let path = &path;
                s.spawn(move || store_in(path, &format!("s{i}"), "v").unwrap());
            }
        });
        assert_eq!(read(&path).unwrap().len(), 16);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_private_and_a_link_stays_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir("private");
        let (path, real) = (dir.0.join("secrets.json"), dir.0.join("real.json"));
        std::fs::write(&real, "{}").unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        store_in(&path, "a", "1").unwrap();
        assert!(std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink());
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(read(&real).unwrap().contains_key("a"));
    }
}
