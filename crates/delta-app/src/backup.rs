//! Pure file-level pre-update backup and verified restore for DELTA's data directory.
//!
//! Snapshots `<data_dir>/settings/**` and regular files in `<data_dir>` (excluding lock files,
//! transient `.tmp` files, `backups/`, `updates/`, and `credentials/` per `D-32`) alongside a
//! SHA-256 manifest so updates can roll back cleanly without any database dependency.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::ErrorEnvelope;
use crate::identity::app_version;

pub const BACKUP_MANIFEST_FILE: &str = "backup-manifest.json";
pub const BACKUP_SCHEMA_VERSION: u32 = 1;
const BACKUP_FILES_DIR: &str = "files";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataBackupManifest {
    pub schema_version: u32,
    pub created_at: String,
    pub app_version: String,
    pub files: BTreeMap<String, String>,
}

/// Stream-compute the lowercase hex SHA-256 digest of a file on disk.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn ensure_not_link(path: &Path) -> Result<(), ErrorEnvelope> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ErrorEnvelope::new(
                    "BACKUP_UNSAFE_LINK",
                    format!("symlink rejected: {}", path.display()),
                    false,
                ));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt as _;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(ErrorEnvelope::new(
                        "BACKUP_UNSAFE_LINK",
                        format!("reparse point rejected: {}", path.display()),
                        false,
                    ));
                }
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(ErrorEnvelope::new("BACKUP_IO", err.to_string(), false)),
    }
}

fn ensure_no_link_in_relative_chain(root: &Path, clean_rel: &Path) -> Result<(), ErrorEnvelope> {
    ensure_not_link(root)?;
    let mut current = root.to_path_buf();
    for component in clean_rel.components() {
        current.push(component.as_os_str());
        ensure_not_link(&current)?;
    }
    Ok(())
}

fn ensure_dir_chain_no_links(root: &Path, rel_dir: &Path) -> Result<(), ErrorEnvelope> {
    ensure_not_link(root)?;
    if !root.exists() {
        fs::create_dir_all(root)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
    }
    ensure_not_link(root)?;
    let mut current = root.to_path_buf();
    for component in rel_dir.components() {
        current.push(component.as_os_str());
        ensure_not_link(&current)?;
        if !current.exists() {
            fs::create_dir(&current)
                .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        }
        ensure_not_link(&current)?;
    }
    Ok(())
}

fn is_excluded_root_entry(name: &str) -> bool {
    name.eq_ignore_ascii_case("backups")
        || name.eq_ignore_ascii_case("updates")
        || name.eq_ignore_ascii_case("credentials")
}

fn is_settings_dir_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("settings")
}

fn is_transient_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "delta.lock"
        || lower == "verification-events.jsonl"
        || lower.ends_with(".tmp")
        || lower.contains(".tmp-")
        || lower.ends_with(".part")
}

fn validate_relative_path(rel: &str) -> Result<PathBuf, ErrorEnvelope> {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.starts_with('\\')
        || rel.contains('\\')
        || rel.contains(':')
    {
        return Err(ErrorEnvelope::new(
            "BACKUP_INVALID_PATH",
            format!("invalid relative backup path '{rel}'"),
            false,
        ));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(ErrorEnvelope::new(
            "BACKUP_INVALID_PATH",
            format!("absolute backup path rejected '{rel}'"),
            false,
        ));
    }
    let mut clean = PathBuf::new();
    let mut first_component: Option<String> = None;
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let Some(part_str) = part.to_str() else {
                    return Err(ErrorEnvelope::new(
                        "BACKUP_INVALID_PATH",
                        format!("non-UTF-8 path component in backup manifest '{rel}'"),
                        false,
                    ));
                };
                if part_str.contains(':') {
                    return Err(ErrorEnvelope::new(
                        "BACKUP_INVALID_PATH",
                        format!("unsafe colon/ADS path component in backup manifest '{rel}'"),
                        false,
                    ));
                }
                if first_component.is_none() {
                    first_component = Some(part_str.to_string());
                }
                clean.push(part);
            }
            _ => {
                return Err(ErrorEnvelope::new(
                    "BACKUP_INVALID_PATH",
                    format!("unsafe path component in backup manifest '{rel}'"),
                    false,
                ));
            }
        }
    }
    let Some(first) = first_component else {
        return Err(ErrorEnvelope::new(
            "BACKUP_INVALID_PATH",
            "empty backup path rejected",
            false,
        ));
    };
    if is_excluded_root_entry(&first) {
        return Err(ErrorEnvelope::new(
            "BACKUP_INVALID_PATH",
            format!("excluded directory path rejected in backup manifest '{rel}'"),
            false,
        ));
    }
    Ok(clean)
}

fn copy_file_atomic_verified(
    src_path: &Path,
    dst_path: &Path,
    expected_hash: &str,
    rel_display: &str,
) -> Result<(), ErrorEnvelope> {
    let parent = dst_path.parent().ok_or_else(|| {
        ErrorEnvelope::new("BACKUP_IO", "restore destination has no parent", false)
    })?;
    let file_name = dst_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let temp_path = parent.join(format!(
        ".{file_name}.{}.restore.tmp",
        uuid::Uuid::new_v4().simple()
    ));

    let write_and_hash = (|| -> io::Result<String> {
        let mut reader = fs::File::open(src_path)?;
        let mut writer = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
        }
        writer.sync_all()?;
        Ok(hex::encode(hasher.finalize()))
    })();

    let actual_hash = match write_and_hash {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            return Err(ErrorEnvelope::new("BACKUP_IO", err.to_string(), true));
        }
    };
    if actual_hash != expected_hash {
        let _ = fs::remove_file(&temp_path);
        return Err(ErrorEnvelope::new(
            "BACKUP_RESTORE_VERIFY_FAILED",
            format!("checksum mismatch while staging restore of '{rel_display}'"),
            true,
        ));
    }
    ensure_not_link(dst_path)?;
    if let Err(err) = fs::rename(&temp_path, dst_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(ErrorEnvelope::new("BACKUP_IO", err.to_string(), true));
    }
    Ok(())
}

fn collect_settings_files(
    data_dir: &Path,
    current: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), ErrorEnvelope> {
    if !current.exists() {
        return Ok(());
    }
    ensure_not_link(current)?;
    let mut entries: Vec<_> = fs::read_dir(current)
        .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        ensure_not_link(&path)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        if meta.is_dir() {
            collect_settings_files(data_dir, &path, out)?;
        } else if meta.is_file() && !is_transient_filename(&name) {
            let rel = path
                .strip_prefix(data_dir)
                .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

/// Create a verified file-level pre-update snapshot of `data_dir` in `backup_dir`.
pub fn create_data_backup(
    data_dir: &Path,
    backup_dir: &Path,
) -> Result<DataBackupManifest, ErrorEnvelope> {
    ensure_not_link(data_dir)?;
    if !data_dir.is_dir() {
        return Err(ErrorEnvelope::new(
            "BACKUP_SOURCE_MISSING",
            format!("data directory does not exist: {}", data_dir.display()),
            false,
        ));
    }
    ensure_not_link(backup_dir)?;
    if backup_dir.exists() {
        let non_empty = fs::read_dir(backup_dir)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?
            .next()
            .is_some();
        if non_empty {
            return Err(ErrorEnvelope::new(
                "BACKUP_TARGET_EXISTS",
                format!("backup directory is not empty: {}", backup_dir.display()),
                false,
            ));
        }
    }

    let mut sources: Vec<(String, PathBuf)> = Vec::new();
    let mut root_entries: Vec<_> = fs::read_dir(data_dir)
        .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
    root_entries.sort_by_key(|e| e.file_name());
    for entry in root_entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_excluded_root_entry(&name) {
            continue;
        }
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        if is_settings_dir_name(&name) {
            ensure_not_link(&path)?;
            if meta.is_dir() {
                collect_settings_files(data_dir, &path, &mut sources)?;
            }
            continue;
        }
        if meta.is_file() && !is_transient_filename(&name) {
            ensure_not_link(&path)?;
            sources.push((name, path));
        }
    }

    let files_root = backup_dir.join(BACKUP_FILES_DIR);
    ensure_not_link(&files_root)?;
    fs::create_dir_all(&files_root)
        .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
    ensure_not_link(&files_root)?;

    let mut files = BTreeMap::new();
    for (rel, src_path) in sources {
        let clean_rel = validate_relative_path(&rel)?;
        let expected_hash = sha256_file(&src_path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        let dst_path = files_root.join(&clean_rel);
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        }
        fs::copy(&src_path, &dst_path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        let copied_hash = sha256_file(&dst_path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        if copied_hash != expected_hash {
            return Err(ErrorEnvelope::new(
                "BACKUP_VERIFY_FAILED",
                format!("checksum mismatch after copying '{rel}'"),
                true,
            ));
        }
        files.insert(rel, copied_hash);
    }

    let manifest = DataBackupManifest {
        schema_version: BACKUP_SCHEMA_VERSION,
        created_at: Utc::now().to_rfc3339(),
        app_version: app_version().to_string(),
        files,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| ErrorEnvelope::new("BACKUP_SERIALIZE", e.to_string(), false))?;
    let manifest_path = backup_dir.join(BACKUP_MANIFEST_FILE);
    let temp_manifest = backup_dir.join(format!(
        "backup-manifest-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let write_res = (|| -> io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_manifest)?;
        f.write_all(&manifest_bytes)?;
        f.sync_all()?;
        fs::rename(&temp_manifest, &manifest_path)
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_manifest);
        return Err(ErrorEnvelope::new("BACKUP_IO", err.to_string(), true));
    }

    Ok(manifest)
}

/// Verify every file hash in `backup_dir` and restore them atomically into `target_dir`.
pub fn restore_data_backup(
    backup_dir: &Path,
    target_dir: &Path,
) -> Result<DataBackupManifest, ErrorEnvelope> {
    ensure_not_link(backup_dir)?;
    ensure_not_link(target_dir)?;

    let manifest_path = backup_dir.join(BACKUP_MANIFEST_FILE);
    ensure_not_link(&manifest_path)?;
    let raw = fs::read(&manifest_path)
        .map_err(|e| ErrorEnvelope::new("BACKUP_MANIFEST_MISSING", e.to_string(), false))?;
    let manifest: DataBackupManifest = serde_json::from_slice(&raw)
        .map_err(|e| ErrorEnvelope::new("BACKUP_MANIFEST_INVALID", e.to_string(), false))?;
    if manifest.schema_version != BACKUP_SCHEMA_VERSION {
        return Err(ErrorEnvelope::new(
            "BACKUP_SCHEMA_UNSUPPORTED",
            format!(
                "unsupported backup schema version {}",
                manifest.schema_version
            ),
            false,
        ));
    }

    let files_root = backup_dir.join(BACKUP_FILES_DIR);
    ensure_not_link(&files_root)?;
    let mut verified: Vec<(String, PathBuf, PathBuf, String)> =
        Vec::with_capacity(manifest.files.len());
    for (rel, expected_hash) in &manifest.files {
        let clean_rel = validate_relative_path(rel)?;
        ensure_no_link_in_relative_chain(&files_root, &clean_rel)?;
        ensure_no_link_in_relative_chain(target_dir, &clean_rel)?;
        let src_path = files_root.join(&clean_rel);
        if !src_path.is_file() {
            return Err(ErrorEnvelope::new(
                "BACKUP_CORRUPTED",
                format!("backup file missing: '{rel}'"),
                false,
            ));
        }
        let actual = sha256_file(&src_path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        if actual != *expected_hash {
            return Err(ErrorEnvelope::new(
                "BACKUP_CORRUPTED",
                format!("checksum mismatch for backup file '{rel}'"),
                false,
            ));
        }
        verified.push((rel.clone(), clean_rel, src_path, actual));
    }

    ensure_dir_chain_no_links(target_dir, Path::new(""))?;
    for (rel, clean_rel, src_path, expected_hash) in verified {
        if let Some(rel_parent) = clean_rel.parent() {
            ensure_dir_chain_no_links(target_dir, rel_parent)?;
        }
        let dst_path = target_dir.join(&clean_rel);
        ensure_not_link(&dst_path)?;
        copy_file_atomic_verified(&src_path, &dst_path, &expected_hash, &rel)?;
        let restored_hash = sha256_file(&dst_path)
            .map_err(|e| ErrorEnvelope::new("BACKUP_IO", e.to_string(), false))?;
        if restored_hash != expected_hash {
            return Err(ErrorEnvelope::new(
                "BACKUP_RESTORE_VERIFY_FAILED",
                format!("checksum mismatch after restoring {}", clean_rel.display()),
                true,
            ));
        }
    }

    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let root = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_backup_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn backup_and_restore_roundtrip_and_tamper_detection() {
        let root = temp_dir("roundtrip");
        let data_dir = root.join("data");
        fs::create_dir_all(data_dir.join("settings/nested")).unwrap();
        fs::create_dir_all(data_dir.join("backups/old")).unwrap();
        fs::create_dir_all(data_dir.join("updates")).unwrap();

        fs::write(
            data_dir.join("settings/layout.json"),
            br#"{"version":1,"close_action":"minimize_to_tray"}"#,
        )
        .unwrap();
        fs::write(
            data_dir.join("settings/nested/pref.json"),
            br#"{"theme":"system"}"#,
        )
        .unwrap();
        fs::write(data_dir.join("user-sentinel.txt"), b"must survive update").unwrap();
        // Excluded files / dirs
        fs::write(data_dir.join("delta.lock"), b"lock").unwrap();
        fs::write(data_dir.join("backups/old/ignore.txt"), b"skip").unwrap();
        fs::write(data_dir.join("updates/installer.exe"), b"skip").unwrap();

        let backup_dir = root.join("snap");
        let manifest = create_data_backup(&data_dir, &backup_dir).unwrap();
        assert_eq!(manifest.schema_version, BACKUP_SCHEMA_VERSION);
        assert_eq!(manifest.files.len(), 3);
        assert!(manifest.files.contains_key("settings/layout.json"));
        assert!(manifest.files.contains_key("settings/nested/pref.json"));
        assert!(manifest.files.contains_key("user-sentinel.txt"));
        assert!(!manifest.files.contains_key("delta.lock"));

        let restored = root.join("restored");
        let restored_manifest = restore_data_backup(&backup_dir, &restored).unwrap();
        assert_eq!(restored_manifest.files, manifest.files);
        assert_eq!(
            fs::read(restored.join("user-sentinel.txt")).unwrap(),
            b"must survive update"
        );
        assert_eq!(
            fs::read(restored.join("settings/nested/pref.json")).unwrap(),
            br#"{"theme":"system"}"#
        );

        // Tamper a backed-up file -> restore must fail closed before touching target.
        fs::write(
            backup_dir.join(BACKUP_FILES_DIR).join("user-sentinel.txt"),
            b"tampered",
        )
        .unwrap();
        let failed_target = root.join("should-not-exist");
        let err = restore_data_backup(&backup_dir, &failed_target).unwrap_err();
        assert_eq!(err.code, "BACKUP_CORRUPTED");
        assert!(!failed_target.exists());

        // Path traversal in manifest -> rejected.
        let mut bad_manifest = manifest.clone();
        bad_manifest
            .files
            .insert("../escape.txt".into(), "0".repeat(64));
        fs::write(
            backup_dir.join(BACKUP_MANIFEST_FILE),
            serde_json::to_vec_pretty(&bad_manifest).unwrap(),
        )
        .unwrap();
        let err = restore_data_backup(&backup_dir, &failed_target).unwrap_err();
        assert_eq!(err.code, "BACKUP_INVALID_PATH");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn backup_excludes_credentials_case_insensitively_and_rejects_tampered_paths() {
        let root = temp_dir("credentials");
        // Lowercase credentials/
        let data_lower = root.join("data-lower");
        fs::create_dir_all(data_lower.join("credentials")).unwrap();
        fs::create_dir_all(data_lower.join("settings")).unwrap();
        fs::write(data_lower.join("credentials/dpapi.bin"), b"secret-lower").unwrap();
        fs::write(data_lower.join("settings/layout.json"), b"{}").unwrap();
        let snap_lower = root.join("snap-lower");
        let m_lower = create_data_backup(&data_lower, &snap_lower).unwrap();
        assert_eq!(m_lower.files.len(), 1);
        assert!(m_lower.files.contains_key("settings/layout.json"));
        assert!(!snap_lower
            .join(BACKUP_FILES_DIR)
            .join("credentials")
            .exists());

        // Mixed-case Credentials/ + Settings/ + Backups/ + Updates/
        let data_mixed = root.join("data-mixed");
        fs::create_dir_all(data_mixed.join("Credentials")).unwrap();
        fs::create_dir_all(data_mixed.join("Backups")).unwrap();
        fs::create_dir_all(data_mixed.join("Updates")).unwrap();
        fs::create_dir_all(data_mixed.join("Settings")).unwrap();
        fs::write(data_mixed.join("Credentials/dpapi.bin"), b"secret-mixed").unwrap();
        fs::write(data_mixed.join("Backups/old.bin"), b"skip").unwrap();
        fs::write(data_mixed.join("Updates/setup.exe"), b"skip").unwrap();
        fs::write(data_mixed.join("Settings/layout.json"), b"{}").unwrap();
        let snap_mixed = root.join("snap-mixed");
        let m_mixed = create_data_backup(&data_mixed, &snap_mixed).unwrap();
        assert_eq!(m_mixed.files.len(), 1);
        assert!(m_mixed
            .files
            .keys()
            .all(|k| !k.to_ascii_lowercase().starts_with("credentials")));
        assert!(!snap_mixed
            .join(BACKUP_FILES_DIR)
            .join("Credentials")
            .exists());

        // Tampered manifests containing credentials/, Credentials/, or NTFS ADS `:` are rejected.
        for bad_rel in [
            "credentials/secret.bin",
            "Credentials/secret.bin",
            "settings/layout.json:ads",
            "C:secret.txt",
        ] {
            let mut tampered = m_lower.clone();
            tampered.files.insert(bad_rel.into(), "0".repeat(64));
            fs::write(
                snap_lower.join(BACKUP_MANIFEST_FILE),
                serde_json::to_vec_pretty(&tampered).unwrap(),
            )
            .unwrap();
            let err = restore_data_backup(&snap_lower, &root.join("out-bad")).unwrap_err();
            assert_eq!(
                err.code, "BACKUP_INVALID_PATH",
                "expected reject for {bad_rel}"
            );
        }

        // Atomic in-place overwrite over an existing file succeeds and leaves no temp files.
        fs::write(
            snap_lower.join(BACKUP_MANIFEST_FILE),
            serde_json::to_vec_pretty(&m_lower).unwrap(),
        )
        .unwrap();
        let existing_target = root.join("existing-target");
        fs::create_dir_all(existing_target.join("settings")).unwrap();
        fs::write(existing_target.join("settings/layout.json"), b"old-bytes").unwrap();
        restore_data_backup(&snap_lower, &existing_target).unwrap();
        assert_eq!(
            fs::read(existing_target.join("settings/layout.json")).unwrap(),
            b"{}"
        );
        let leftovers: Vec<_> = fs::read_dir(existing_target.join("settings"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "atomic restore left temp files behind"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    fn create_dir_link(link_path: &Path, target_path: &Path) {
        #[cfg(windows)]
        {
            use std::collections::BTreeMap;
            use std::ffi::OsStr;
            // Directory junctions (`mklink /J`) work on Windows without Administrator privileges.
            // Normalize `/` to `\` because `cmd /C mklink` parses `/` as an option switch.
            let link_arg = link_path.display().to_string().replace('/', "\\");
            let target_arg = target_path.display().to_string().replace('/', "\\");
            let res = crate::run_quiet_command(
                OsStr::new("cmd"),
                ["/C", "mklink", "/J", &link_arg, &target_arg],
                None,
                &BTreeMap::new(),
            )
            .expect("spawn mklink /J");
            assert_eq!(
                res.status_code,
                Some(0),
                "mklink /J failed: {} {}",
                res.stdout,
                res.stderr
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target_path, link_path).expect("create symlink");
        }
    }

    #[test]
    fn backup_and_restore_reject_symlinks_and_junctions() {
        let root = temp_dir("links");
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), b"outside").unwrap();

        // 1. Source directory containing a junction under settings/ -> rejected on backup.
        let data_with_link = root.join("data-link");
        fs::create_dir_all(data_with_link.join("settings")).unwrap();
        let src_link = data_with_link.join("settings/escape");
        create_dir_link(&src_link, &outside);
        let err = create_data_backup(&data_with_link, &root.join("snap-src-link")).unwrap_err();
        assert_eq!(err.code, "BACKUP_UNSAFE_LINK");
        let _ = fs::remove_dir(&src_link);

        // Create a valid snapshot for restore link tests.
        let clean_data = root.join("clean-data");
        fs::create_dir_all(clean_data.join("settings")).unwrap();
        fs::write(clean_data.join("settings/layout.json"), b"{\"version\":1}").unwrap();
        let clean_snap = root.join("clean-snap");
        create_data_backup(&clean_data, &clean_snap).unwrap();

        // 2. Target directory with a junction at target/settings -> rejected on restore, outside untouched.
        let target_with_link = root.join("target-link");
        fs::create_dir_all(&target_with_link).unwrap();
        let dst_link = target_with_link.join("settings");
        create_dir_link(&dst_link, &outside);
        let err = restore_data_backup(&clean_snap, &target_with_link).unwrap_err();
        assert_eq!(err.code, "BACKUP_UNSAFE_LINK");
        assert!(!outside.join("layout.json").exists());
        let _ = fs::remove_dir(&dst_link);

        // 3. Backup files/settings replaced with a junction -> rejected on restore.
        let backup_settings = clean_snap.join(BACKUP_FILES_DIR).join("settings");
        fs::remove_dir_all(&backup_settings).unwrap();
        fs::write(outside.join("layout.json"), b"{\"version\":1}").unwrap();
        create_dir_link(&backup_settings, &outside);
        let err =
            restore_data_backup(&clean_snap, &root.join("target-after-src-link")).unwrap_err();
        assert_eq!(err.code, "BACKUP_UNSAFE_LINK");
        let _ = fs::remove_dir(&backup_settings);

        fs::remove_dir_all(&root).unwrap();
    }
}
