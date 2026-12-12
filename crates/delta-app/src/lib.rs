//! Platform, lifecycle, update, credential, and file-backup infrastructure shared by
//! `delta-desktop` and `delta-cli` (`D-43`).

pub mod backup;
pub mod credentials;
pub mod error;
pub mod identity;
pub mod instance;
pub mod market_data;
pub mod paths;
pub mod process;
pub mod update;
pub mod version;

pub use backup::*;
pub use credentials::*;
pub use error::*;
pub use identity::*;
pub use instance::*;
pub use paths::*;
pub use process::*;
pub use version::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s10_control_chars_and_window_sentinel() {
        apply_process_quiet_guards();
        let raw = "Bad\x07Bell and \x1b[31mANSI\x1b[0m and \x00Null\nNextLine";
        let sanitized = sanitize_terminal_output(raw);
        assert!(!sanitized.contains('\x07'));
        assert!(!sanitized.contains('\x1b'));
        assert!(sanitized.contains("\\x07"));
        assert!(sanitized.contains("\\x1b[31m"));
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn test_s11_channel_resolution_and_non_writable_no_fallback() {
        let tmp_root = std::env::temp_dir().join(format!("delta_app_s11_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Create a regular file and pass it as cli_data_dir: must fail with DataDirNotWritable
        let file_as_dir = tmp_root.join("not_a_directory.txt");
        std::fs::write(&file_as_dir, b"file").unwrap();
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&file_as_dir)).unwrap();
        let err = ensure_writable_data_dir(&paths.data_dir);
        assert!(err.is_err());

        // Exclusive lock contention in-process check
        let valid_dir = tmp_root.join("valid_data");
        let lock1 = InstanceLock::acquire(&valid_dir).unwrap();
        let lock2 = InstanceLock::acquire(&valid_dir);
        assert!(lock2.is_err());
        drop(lock1);
        let lock3 = InstanceLock::acquire(&valid_dir);
        assert!(lock3.is_ok());
        drop(lock3);

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_s04_credential_store_and_redaction() {
        let root = std::env::var_os("DELTA_TEST_ROOT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("delta_cred_unit_{}", uuid::Uuid::new_v4()));
        let store = CredentialStore::new(&root, "delta-test-unit");
        let secret = "unit-test-cred-value-123";
        let opaque = store.set_secret("tiingo", "unit_user", secret).unwrap();
        assert!(opaque.starts_with("credential://delta-test-unit:tiingo"));
        assert!(!opaque.contains(secret));
        // D-32: one DPAPI-encrypted file under the data directory, no plaintext on disk.
        let files: Vec<_> = std::fs::read_dir(store.directory())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1);
        let raw = std::fs::read(&files[0]).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains(secret));
        assert_eq!(store.get_secret("tiingo", "unit_user").unwrap(), secret);
        // The slot is bound into the encryption: a file moved to another slot or namespace
        // does not decrypt, and a damaged file is an error rather than a wrong secret.
        store.set_secret("tiingo", "other_user", "x-other").unwrap();
        let other = store.directory().join(format!(
            "{}.{}.bin",
            hex::encode("tiingo"),
            hex::encode("other_user")
        ));
        std::fs::copy(&files[0], &other).unwrap();
        assert!(store.get_secret("tiingo", "other_user").is_err());
        let foreign = CredentialStore::new(&root, "delta-test-other");
        std::fs::create_dir_all(foreign.directory()).unwrap();
        std::fs::copy(
            &files[0],
            foreign.directory().join(files[0].file_name().unwrap()),
        )
        .unwrap();
        assert!(foreign.get_secret("tiingo", "unit_user").is_err());
        let mut damaged = raw.clone();
        *damaged.last_mut().unwrap() ^= 0xff;
        std::fs::write(&files[0], &damaged).unwrap();
        assert!(store.get_secret("tiingo", "unit_user").is_err());
        store.delete_secret("tiingo", "unit_user").unwrap();
        assert!(matches!(
            store.get_secret("tiingo", "unit_user"),
            Err(credentials::CredentialError::NotFound(_))
        ));
        store.delete_secret("tiingo", "unit_user").unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        let redacted = redact_secrets("Bearer unit-test-cred-value-123 failed", &[secret]);
        assert!(!redacted.contains(secret));
        assert!(redacted.contains("[REDACTED_SECRET]"));
    }
}
