//! Shared stage verification helpers for M3 packaging, installer, and quietness gates (`D-25`, `D-43`).

use super::{cli_args::to_sanitized_pretty_json, CaseResultRecord, VerifyStageReport};
use chrono::Utc;
use delta_app::{current_process_priority, run_quiet_command, ErrorEnvelope, QuietCommandResult};
use sha2::{Digest, Sha256};
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub(crate) fn failure(code: &str, error: impl std::fmt::Display) -> ErrorEnvelope {
    ErrorEnvelope::new(code, error.to_string(), false)
}

pub(crate) fn ensure(
    code: &str,
    condition: bool,
    message: impl std::fmt::Display,
) -> Result<(), ErrorEnvelope> {
    if condition {
        Ok(())
    } else {
        Err(failure(code, message))
    }
}

pub(crate) fn rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
        .replace('\\', "/")
}

fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

pub(crate) fn source_files(directory: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if is_symlink_or_reparse_point(&meta) {
            return Err(std::io::Error::other("source symlink rejected"));
        }
        if meta.is_dir() {
            source_files(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

pub(crate) fn source_fingerprint(root: &Path) -> Result<String, ErrorEnvelope> {
    let mut files = Vec::new();
    source_files(&root.join("crates"), &mut files).map_err(|e| failure("fingerprint", e))?;
    source_files(&root.join("tests/fixtures"), &mut files)
        .map_err(|e| failure("fingerprint", e))?;
    files.retain(|p| {
        p.extension().is_some_and(|e| {
            [
                "rs", "toml", "json", "csv", "xml", "nsi", "ico", "svg", "zip", "sig",
            ]
            .contains(&e.to_str().unwrap_or_default())
        })
    });
    files.extend(
        [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "clippy.toml",
            "scripts/_quiet.py",
            "scripts/check_docs.py",
            "scripts/collect_third_party_licenses.py",
            "scripts/deps.py",
            "scripts/deps-exceptions.json",
            "scripts/test_collect_third_party_licenses.py",
            "scripts/test_deps.py",
            "LICENSE",
            "THIRD-PARTY-NOTICES.txt",
            "release-keys/release-signing-key.json",
            "docs/delivery/m3-stage-cases.json",
            "scripts/generate_icon.py",
        ]
        .map(|p| root.join(p)),
    );
    files.sort();
    files.dedup();
    let mut hash = Sha256::new();
    for path in files {
        let name = path
            .strip_prefix(root)
            .map_err(|e| failure("fingerprint", e))?
            .to_string_lossy()
            .replace('\\', "/");
        let raw = fs::read(&path).map_err(|e| failure("fingerprint", e))?;
        if path.extension().is_some_and(|e| e == "ico" || e == "zip") {
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update((raw.len() as u64).to_le_bytes());
            hash.update(raw);
            continue;
        }
        // Every fingerprinted file is text with `eol=lf` in .gitattributes. Git treats a
        // CRLF working copy as unchanged, so hash the normalized bytes that are committed.
        let mut bytes = Vec::with_capacity(raw.len());
        let mut iter = raw.iter().peekable();
        while let Some(&byte) = iter.next() {
            if byte == b'\r' && iter.peek() == Some(&&b'\n') {
                continue;
            }
            bytes.push(byte);
        }
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    Ok(hex::encode(hash.finalize()))
}

pub(crate) fn owned_test_directories() -> std::io::Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    for item in fs::read_dir(env::temp_dir())? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if item.file_type()?.is_dir()
            && [
                "delta-regression-",
                "delta-package-regression-",
                "delta-license-regression-",
                "delta_app_s11_",
                "delta_backup_",
                "delta_settings_",
                "delta_cred_unit_",
                "delta_m3_",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            paths.insert(item.path());
        }
    }
    Ok(paths)
}

pub(crate) fn record_tests(text: &str, tests: &mut BTreeMap<String, String>) {
    for line in text.lines() {
        if let Some(line) = line.strip_prefix("test ") {
            if let Some((name, status)) = line.split_once(" ... ") {
                let status = if status == "ok" {
                    "passed"
                } else if status.starts_with("ignored") {
                    "not-run"
                } else {
                    "failed"
                };
                tests.insert(name.into(), status.into());
            }
        }
    }
}

pub(crate) fn default_gate_jobs() -> usize {
    env::var("DELTA_GATE_JOBS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get().saturating_sub(2).max(1))
                .unwrap_or(1)
        })
}

pub(crate) fn build_gate_env(temp: &Path, jobs: usize) -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            "DELTA_DATA_DIR".into(),
            temp.join("gate-data").display().to_string(),
        ),
        (
            "DELTA_DOCUMENTS_DIR".into(),
            temp.join("gate-documents").display().to_string(),
        ),
        (
            "LOCALAPPDATA".into(),
            temp.join("gate-localappdata").display().to_string(),
        ),
        (
            "DELTA_TEST_ROOT".into(),
            temp.join("tests").display().to_string(),
        ),
        ("CARGO_BUILD_JOBS".into(), jobs.to_string()),
        ("CARGO_INCREMENTAL".into(), "0".into()),
        ("PYTHONUTF8".into(), "1".into()),
        ("RUST_TEST_THREADS".into(), jobs.to_string()),
    ])
}

pub(crate) fn make_initial_report(
    stage: &str,
    plan_version: &str,
    live_mode: bool,
    source_fingerprint: String,
    jobs: usize,
    path_observation_scope: &str,
) -> VerifyStageReport {
    VerifyStageReport {
        stage: stage.into(),
        plan_version: plan_version.into(),
        executed_at: Utc::now().to_rfc3339(),
        live_mode,
        source_fingerprint,
        visible_window_count: 0,
        window_details: Vec::new(),
        temp_residual_dirs: 0,
        outside_temp_created_dirs: 0,
        path_observation_scope: path_observation_scope.into(),
        release_data_dir_touched: false,
        poc_results: Vec::new(),
        case_results: Vec::new(),
        live_probes: Vec::new(),
        overall_status: "running".into(),
        gate_jobs: jobs,
        process_priority: current_process_priority(),
        test_results: BTreeMap::new(),
        log_files: BTreeMap::new(),
        errors: Vec::new(),
    }
}

pub(crate) fn record_execution_outcome(
    report: &mut VerifyStageReport,
    execution: std::thread::Result<Result<(), ErrorEnvelope>>,
) {
    match execution {
        Ok(Ok(())) => {}
        Ok(Err(error)) => report
            .errors
            .push(format!("{}: {}", error.code, error.message)),
        Err(payload) => report
            .errors
            .push(format!("gate panic: {}", extract_panic_message(&*payload))),
    }
}

fn extract_panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic")
}

pub(crate) fn run_logged_command(
    root: &Path,
    logs: &Path,
    report: &mut VerifyStageReport,
    key: &str,
    program: &OsStr,
    args: Vec<String>,
    env: &BTreeMap<String, String>,
) -> Result<QuietCommandResult, ErrorEnvelope> {
    let res = run_quiet_command(program, args, Some(root), env).map_err(|e| failure(key, e))?;
    let path = logs.join(format!("{key}.json"));
    fs::write(
        &path,
        serde_json::to_vec_pretty(&res).map_err(|e| failure(key, e))?,
    )
    .map_err(|e| failure(key, e))?;
    report.log_files.insert(key.into(), rel_path(root, &path));
    Ok(res)
}

pub(crate) struct MechanicalGateConfig<'a> {
    pub stage_prefix: &'a str,
    pub work_package: &'a str,
    pub clippy_locked: bool,
    pub test_locked: bool,
}

pub(crate) fn run_mechanical_gates(
    root: &Path,
    logs: &Path,
    report: &mut VerifyStageReport,
    gate_env: &BTreeMap<String, String>,
    cfg: MechanicalGateConfig<'_>,
) -> Result<(), ErrorEnvelope> {
    let mut clippy_args = vec!["clippy", "--workspace", "--all-targets"];
    if cfg.clippy_locked {
        clippy_args.push("--locked");
    }
    clippy_args.extend(["--", "-D", "warnings"]);

    let mut test_args = vec!["test", "--workspace"];
    if cfg.test_locked {
        test_args.push("--locked");
    }

    let g01 = format!("{}-G-01", cfg.stage_prefix);
    let g02 = format!("{}-G-02", cfg.stage_prefix);
    let g03 = format!("{}-G-03", cfg.stage_prefix);
    let g04 = format!("{}-G-04", cfg.stage_prefix);
    let g05 = format!("{}-G-05", cfg.stage_prefix);

    let steps: [(&str, &str, Vec<&str>); 5] = [
        (&g01, "python", vec!["scripts/check_docs.py"]),
        (&g02, "git", vec!["diff", "--check"]),
        (&g03, "cargo", vec!["fmt", "--all", "--check"]),
        (&g04, "cargo", clippy_args),
        (&g05, "cargo", test_args),
    ];

    for (id, program, args) in steps {
        let started = Instant::now();
        let res = run_logged_command(
            root,
            logs,
            report,
            id,
            OsStr::new(program),
            args.iter().map(|s| (*s).to_string()).collect(),
            gate_env,
        )?;
        if id == g05 {
            record_tests(&res.stdout, &mut report.test_results);
        }
        let passed = res.status_code == Some(0) && !res.timed_out;
        let rel_log = report.log_files.get(id).cloned().unwrap_or_default();
        report.case_results.push(CaseResultRecord {
            case_id: id.into(),
            work_package: cfg.work_package.into(),
            tier: "required".into(),
            status: if passed { "passed" } else { "failed" }.into(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            evidence: format!(
                "{program} {}; exit={:?}; log {rel_log}",
                args.join(" "),
                res.status_code,
            ),
        });
        if !passed {
            return Err(failure("gate_failed", format!("{id}: see {rel_log}")));
        }
    }
    Ok(())
}

pub(crate) fn record_mapped_case(
    report: &mut VerifyStageReport,
    g05_id: &str,
    id: &str,
    package: &str,
    tier: &str,
    names: &[&str],
    extra: Option<&str>,
) {
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| report.test_results.get(*n).is_none_or(|s| s != "passed"))
        .collect();
    let mut evidence = format!("{g05_id} captured test results: {}", names.join(", "));
    if !missing.is_empty() {
        evidence.push_str(&format!("; NOT PASSED: {}", missing.join(", ")));
    }
    if let Some(extra) = extra {
        evidence.push_str("; ");
        evidence.push_str(extra);
    }
    report.case_results.push(CaseResultRecord {
        case_id: id.into(),
        work_package: package.into(),
        tier: tier.into(),
        status: if missing.is_empty() {
            "passed"
        } else {
            "failed"
        }
        .into(),
        elapsed_ms: 0,
        evidence,
    });
}

// ---------------------------------------------------------------------------
// Unified D-25 quietness monitor (`XCR-10`, `XCR-U04`, `CLI-B14`)
// ---------------------------------------------------------------------------

type ProcessMatcher = Arc<dyn Fn(u32, &str) -> bool + Send + Sync + 'static>;

#[cfg(windows)]
fn process_image(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let len = (size as usize).min(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

#[cfg(windows)]
fn sample_monitored_windows(
    matcher: &ProcessMatcher,
    include_pid_in_label: bool,
    foreground_label: &str,
    findings: &Mutex<BTreeSet<String>>,
) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    struct VisitCtx<'a> {
        matcher: &'a ProcessMatcher,
        include_pid_in_label: bool,
        findings: &'a Mutex<BTreeSet<String>>,
    }

    fn describe_owned(hwnd: HWND, ctx: &VisitCtx<'_>) -> Option<String> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let image = process_image(pid).unwrap_or_default();
            if !(ctx.matcher)(pid, &image) {
                return None;
            }
            let mut title = [0u16; 256];
            let raw_len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            let len = raw_len.clamp(0, title.len() as i32) as usize;
            let base = image.rsplit(['\\', '/']).next().unwrap_or(&image);
            let text = String::from_utf16_lossy(&title[..len]);
            if ctx.include_pid_in_label {
                Some(format!("pid={pid} {base} \"{text}\""))
            } else {
                Some(format!("{base} \"{text}\""))
            }
        }
    }

    // Never panic across the Win32 `extern "system"` callback boundary (`XCR-U04`).
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        if lparam == 0 {
            return 1;
        }
        let ctx = &*(lparam as *const VisitCtx<'_>);
        if delta_app::window_is_perceivable(hwnd as isize) {
            if let Some(text) = describe_owned(hwnd, ctx) {
                ctx.findings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(format!("visible window: {text}"));
            }
        }
        1
    }

    let ctx = VisitCtx {
        matcher,
        include_pid_in_label,
        findings,
    };
    unsafe {
        let foreground = GetForegroundWindow();
        if !foreground.is_null() {
            if let Some(text) = describe_owned(foreground, &ctx) {
                findings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(format!("{foreground_label}: {text}"));
            }
        }
        EnumWindows(Some(visit), &ctx as *const VisitCtx<'_> as LPARAM);
    }
}

#[cfg(not(windows))]
fn sample_monitored_windows(
    _matcher: &ProcessMatcher,
    _include_pid_in_label: bool,
    _foreground_label: &str,
    _findings: &Mutex<BTreeSet<String>>,
) {
}

pub(crate) struct QuietnessMonitor {
    stop: Arc<AtomicBool>,
    findings: Arc<Mutex<BTreeSet<String>>>,
    samples: Arc<Mutex<u64>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl QuietnessMonitor {
    pub(crate) fn for_predicate(
        interval: Duration,
        include_pid_in_label: bool,
        foreground_label: &'static str,
        matcher: impl Fn(u32, &str) -> bool + Send + Sync + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let findings = Arc::new(Mutex::new(BTreeSet::new()));
        let samples = Arc::new(Mutex::new(0u64));
        let matcher: ProcessMatcher = Arc::new(matcher);
        let thread = {
            let (stop, findings, samples) = (
                Arc::clone(&stop),
                Arc::clone(&findings),
                Arc::clone(&samples),
            );
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    sample_monitored_windows(
                        &matcher,
                        include_pid_in_label,
                        foreground_label,
                        &findings,
                    );
                    *samples.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                    std::thread::sleep(interval);
                }
            })
        };
        Self {
            stop,
            findings,
            samples,
            thread: Some(thread),
        }
    }

    pub(crate) fn finish(mut self) -> (u64, Vec<String>) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let samples = *self.samples.lock().unwrap_or_else(|e| e.into_inner());
        let findings = self
            .findings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        (samples, findings)
    }
}

impl Drop for QuietnessMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Report status validation & sanitized finalization
// ---------------------------------------------------------------------------

pub(crate) fn validate_report_statuses(report: &mut VerifyStageReport) {
    let invalid_statuses: Vec<String> = report
        .case_results
        .iter()
        .map(|result| result.status.as_str())
        .chain(
            report
                .poc_results
                .iter()
                .map(|result| result.status.as_str()),
        )
        .chain(report.test_results.values().map(String::as_str))
        .filter(|status| !matches!(*status, "passed" | "failed" | "blocked" | "not-run"))
        .map(str::to_owned)
        .collect();
    for status in invalid_statuses {
        report
            .errors
            .push(format!("invalid verification status: {status}"));
    }
}

pub(crate) fn finalize_and_write_report(
    report: &mut VerifyStageReport,
    report_path: &Path,
    failed: bool,
    required_not_run: Option<bool>,
) -> Result<ExitCode, ErrorEnvelope> {
    validate_report_statuses(report);
    let failed = failed || !report.errors.is_empty();
    report.overall_status = if failed {
        "failed"
    } else if required_not_run == Some(true) {
        "not-run"
    } else {
        "passed"
    }
    .into();
    let json = to_sanitized_pretty_json(report).map_err(|e| failure("report", e.message))?;
    fs::write(report_path, &json).map_err(|e| failure("report", e))?;
    println!("{json}");
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_report_statuses_flags_unknown_values() {
        let mut report = make_initial_report("M3", "1.0", false, "fp".into(), 1, "scope");
        report.case_results.push(CaseResultRecord {
            case_id: "X-1".into(),
            work_package: "W1".into(),
            tier: "required".into(),
            status: "bogus".into(),
            elapsed_ms: 0,
            evidence: "ev".into(),
        });
        validate_report_statuses(&mut report);
        assert!(report
            .errors
            .iter()
            .any(|e| e.contains("invalid verification status: bogus")));
    }

    #[test]
    fn source_fingerprint_computes_64_hex_digest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fp = source_fingerprint(&root).unwrap();
        assert_eq!(fp.len(), 64);
        assert!(fp.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
