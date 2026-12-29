mod cli_args;
mod installer;
mod kline_cmd;
mod packaging;
mod verify_common;
mod verify_m3;

use chrono::Utc;
use cli_args::{
    ensure_no_extra_args, extract_global_flags, print_error, print_json, FlagSpec, ParsedFlags,
};
use delta_app::{
    apply_process_quiet_guards, resolve_app_paths, sanitize_terminal_output, BuildChannel,
    CredentialStore, ErrorEnvelope, InstanceLock, QuietJobObject,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use verify_m3::run_verify_stage_m3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PocResultRecord {
    pub id: String,
    pub title: String,
    pub status: String,
    pub metrics: BTreeMap<String, serde_json::Value>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResultRecord {
    pub case_id: String,
    pub work_package: String,
    pub tier: String,
    pub status: String,
    pub elapsed_ms: u64,
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyStageReport {
    pub stage: String,
    pub plan_version: String,
    pub executed_at: String,
    pub live_mode: bool,
    pub source_fingerprint: String,
    pub visible_window_count: usize,
    pub window_details: Vec<delta_app::WindowEvidence>,
    pub temp_residual_dirs: usize,
    pub outside_temp_created_dirs: usize,
    pub path_observation_scope: String,
    pub release_data_dir_touched: bool,
    pub poc_results: Vec<PocResultRecord>,
    pub case_results: Vec<CaseResultRecord>,
    pub live_probes: Vec<serde_json::Value>,
    pub overall_status: String,
    pub gate_jobs: usize,
    pub process_priority: String,
    pub test_results: BTreeMap<String, String>,
    pub log_files: BTreeMap<String, String>,
    pub errors: Vec<String>,
}

fn main() -> ExitCode {
    apply_process_quiet_guards();
    let _job = QuietJobObject::new().inspect(|j| {
        let _ = j.assign_current_process();
    });

    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match dispatch_cli(&args) {
        Ok(code) => code,
        Err(err) => {
            print_error(&err);
            ExitCode::from(1)
        }
    }
}

fn print_usage() {
    println!(
        "delta-cli (D-43 clean NSH shell baseline) - packaging, installer, credential, control and M3 gate operations\n\
         Subcommands:\n\
         - credential set|get|delete --provider <p> --user <u> --stdin [--prefix <pfx>]\n\
         - kline download|update|list|read|delete|symbols [--symbol BTC-USDT] [--market spot|swap] [--timeframe 15m] [--range 30d]\n\
         - package-build --identity delta-test|delta-dev-test [--version <v>] [--out-dir <dir>] (installer in dist/; older ones of that identity removed)\n\
         - install-release --package <signed-setup.exe> (verify and install on clean main, then start with --background)\n\
         - release-build --version 0.1.N [--key-file <file>] [--out-dir <dir>] | release-build --test-identity --key-file <throw-away key> (test rehearsal)\n\
         - release-verify --dir <release dir> --version 0.1.N (verify signed release bundle & tamper rejection with embedded public key)\n\
         - release-rehearse (isolated delta-test upgrade + tamper-rejection rehearsal with throw-away key)\n\
         - update-test-source --release-dir <test release dir> [--seconds <n>] (loopback source for H-04)\n\
         - release-keygen [--key-file <file>] (default %APPDATA%/delta-release/update-signing.key; back up that file)\n\
         - control focus|quit-for-update [--identity <id>] [--timeout-secs <n>]\n\
         - verify-stage --stage M3 --plan-version 1.0 [--installer] [--ui-smoke]\n\
         - --build-info | --version | --help\n\
         Test and migration diagnostics only: package-portable-build, package-install, package-uninstall"
    );
}

fn dispatch_cli(args: &[String]) -> Result<ExitCode, ErrorEnvelope> {
    let sub = args[0].as_str();
    let tail = &args[1..];

    let allow_raw_channel = matches!(sub, "package-install" | "package-uninstall");
    let (globals, sub_args) = extract_global_flags(tail, allow_raw_channel)?;
    let cli_data_dir = globals.data_dir;
    let channel_override = globals.channel_override;

    if BuildChannel::current() != BuildChannel::Release
        && channel_override == Some(BuildChannel::Release)
        && !allow_raw_channel
    {
        return Err(ErrorEnvelope::new(
            "channel_isolation",
            "source builds cannot select the release channel",
            false,
        ));
    }

    if !allow_raw_channel && channel_override == Some(BuildChannel::Dev) {
        return Err(ErrorEnvelope::new(
            "channel_isolation",
            "use the source sandbox or an isolated test package",
            false,
        ));
    }

    match sub {
        "--build-info" => {
            ensure_no_extra_args("--build-info", &sub_args)?;
            println!("{}", delta_app::build_info("delta-cli"));
            Ok(ExitCode::SUCCESS)
        }
        "--version" | "-V" => {
            ensure_no_extra_args("--version", &sub_args)?;
            println!(
                "{} {} ({})",
                delta_app::InstallIdentity::current()
                    .map(delta_app::InstallIdentity::cli_exe)
                    .unwrap_or("delta-cli"),
                delta_app::app_version(),
                BuildChannel::current().as_str()
            );
            Ok(ExitCode::SUCCESS)
        }
        "package-build" | "installer-build" | "install-release" | "install-test"
        | "release-build" | "release-verify" | "release-rehearse" | "release-keygen"
        | "control" | "update-test-source" | "__migrate-portable" => {
            let canonical = if sub == "installer-build" {
                "package-build"
            } else {
                sub
            };
            installer_command(canonical, &sub_args)
        }
        "package-portable-build" => {
            let flags = ParsedFlags::parse(
                "package-portable-build",
                &sub_args,
                FlagSpec {
                    value_flags: &["--out-dir"],
                    ..Default::default()
                },
            )?;
            let root =
                env::current_dir().map_err(|e| ErrorEnvelope::new("cwd", e.to_string(), false))?;
            let output = flags
                .one("--out-dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join(".local/reports/m3/portable"));
            let artifacts = packaging::build_packages(&root, &output)?;
            print_json(&artifacts);
            Ok(ExitCode::SUCCESS)
        }
        "--help" | "-h" | "help" => {
            print_usage();
            Ok(ExitCode::SUCCESS)
        }
        "__internal-crash-test" => {
            apply_process_quiet_guards();
            std::process::abort();
        }
        "__internal-hold-lock" => {
            let flags = ParsedFlags::parse(
                "__internal-hold-lock",
                &sub_args,
                FlagSpec {
                    value_flags: &["--ms"],
                    ..Default::default()
                },
            )?;
            let dir = cli_data_dir
                .ok_or_else(|| ErrorEnvelope::new("missing_arg", "--data-dir required", false))?;
            let ms: u64 = flags.opt_parsed("--ms", "invalid_integer")?.unwrap_or(1000);
            let _lock = InstanceLock::acquire(&dir)
                .map_err(|e| ErrorEnvelope::new("instance_locked", e.to_string(), true))?;
            println!("LOCKED");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            std::thread::sleep(Duration::from_millis(ms));
            Ok(ExitCode::SUCCESS)
        }
        "__internal-hold-lock-tree" => {
            ensure_no_extra_args("__internal-hold-lock-tree", &sub_args)?;
            let directory = cli_data_dir
                .ok_or_else(|| ErrorEnvelope::new("missing_arg", "--data-dir required", false))?;
            let _lock = InstanceLock::acquire(&directory)
                .map_err(|e| ErrorEnvelope::new("instance_locked", e.to_string(), false))?;
            let mut descendant = delta_app::spawn_quiet_child(
                env::current_exe()
                    .map_err(|e| ErrorEnvelope::new("exe", e.to_string(), false))?
                    .as_os_str(),
                [
                    "__internal-hold-lock",
                    "--data-dir",
                    &directory.join("descendant").display().to_string(),
                    "--ms",
                    "10000",
                ],
                &BTreeMap::new(),
            )
            .map_err(|e| ErrorEnvelope::new("spawn", e, false))?;
            std::thread::sleep(Duration::from_secs(10));
            descendant
                .wait()
                .map_err(|e| ErrorEnvelope::new("wait", e.to_string(), false))?;
            Ok(ExitCode::SUCCESS)
        }
        "__internal-credential-read" => {
            let flags = ParsedFlags::parse(
                "__internal-credential-read",
                &sub_args,
                FlagSpec {
                    value_flags: &["--prefix", "--provider", "--user"],
                    ..Default::default()
                },
            )?;
            let prefix = flags
                .one("--prefix")
                .filter(|s| s.starts_with("delta-test-"))
                .map(str::to_string)
                .ok_or_else(|| {
                    ErrorEnvelope::new(
                        "test_namespace_required",
                        "internal credential probe requires a delta-test- namespace",
                        false,
                    )
                })?;
            let provider = flags.one("--provider").unwrap_or("tiingo");
            let user = flags.one("--user").unwrap_or("default");
            let dir = cli_data_dir
                .as_deref()
                .ok_or_else(|| ErrorEnvelope::new("missing_arg", "--data-dir required", false))?;
            let store = CredentialStore::new(dir, prefix);
            let val = store
                .get_secret(provider, user)
                .map_err(|e| ErrorEnvelope::new("credential_error", e.to_string(), false))?;
            println!("{}", sanitize_terminal_output(&val));
            Ok(ExitCode::SUCCESS)
        }
        "credential" => {
            let action = sub_args.first().map(String::as_str).unwrap_or("");
            if !matches!(action, "set" | "get" | "delete") {
                return Err(ErrorEnvelope::new(
                    "invalid_subcommand",
                    "expected 'credential set|get|delete'",
                    false,
                ));
            }
            let flags = ParsedFlags::parse(
                &format!("credential {action}"),
                &sub_args[1..],
                FlagSpec {
                    value_flags: &["--provider", "--user", "--prefix"],
                    switches: if action == "set" { &["--stdin"] } else { &[] },
                    optional_value_flags: if action == "set" { &["--secret"] } else { &[] },
                    aliases: &[],
                },
            )?;
            let provider = flags.one("--provider").unwrap_or("tiingo");
            let user = flags.one("--user").unwrap_or("default");
            // D-32: credentials are DPAPI-encrypted files in the data directory.
            let paths = resolve_app_paths(channel_override, cli_data_dir.as_deref())
                .map_err(|e| ErrorEnvelope::new("path_error", e.to_string(), false))?;
            let store = if let Some(pfx) = flags.one("--prefix") {
                if !pfx.starts_with("delta-test-") {
                    return Err(ErrorEnvelope::new(
                        "credential_namespace",
                        "custom credential prefixes are restricted to delta-test-*",
                        false,
                    ));
                }
                CredentialStore::new(&paths.data_dir, pfx)
            } else {
                CredentialStore::for_paths(&paths)
            };
            match action {
                "set" => {
                    if flags.has("--secret") || !flags.has("--stdin") {
                        return Err(ErrorEnvelope::new(
                            "credential_input",
                            "use --stdin to supply the secret; command-line secrets are rejected",
                            false,
                        ));
                    }
                    let mut raw_secret = String::new();
                    std::io::stdin()
                        .take(16384 + 2 + 1)
                        .read_to_string(&mut raw_secret)
                        .map_err(|_| {
                            ErrorEnvelope::new(
                                "credential_input",
                                "cannot read secret from stdin",
                                false,
                            )
                        })?;
                    let secret = raw_secret.trim_end_matches(['\r', '\n']);
                    if secret.trim().is_empty() || secret.len() > 16384 {
                        return Err(ErrorEnvelope::new(
                            "credential_input",
                            "empty or oversized secret",
                            false,
                        ));
                    }
                    let r = store.set_secret(provider, user, secret).map_err(|e| {
                        ErrorEnvelope::new("credential_error", e.to_string(), false)
                    })?;
                    print_json(&serde_json::json!({"status": "set", "reference": r}));
                    Ok(ExitCode::SUCCESS)
                }
                "get" => {
                    let _ = store.get_secret(provider, user).map_err(|e| {
                        ErrorEnvelope::new("credential_error", e.to_string(), false)
                    })?;
                    print_json(&serde_json::json!({
                        "status": "found",
                        "reference": store.opaque_reference(provider),
                    }));
                    Ok(ExitCode::SUCCESS)
                }
                "delete" => {
                    store.delete_secret(provider, user).map_err(|e| {
                        ErrorEnvelope::new("credential_error", e.to_string(), false)
                    })?;
                    print_json(&serde_json::json!({"status": "deleted"}));
                    Ok(ExitCode::SUCCESS)
                }
                _ => unreachable!("action validated above"),
            }
        }
        "package-install" => {
            let flags = ParsedFlags::parse(
                "package-install",
                &sub_args,
                FlagSpec {
                    value_flags: &["--package-dir", "--local-app-data", "--out-dir"],
                    ..Default::default()
                },
            )?;
            let root = flags
                .one("--package-dir")
                .map(PathBuf::from)
                .map(Ok)
                .unwrap_or_else(env::current_dir)
                .map_err(|e| ErrorEnvelope::new("cwd", e.to_string(), false))?;
            let local_app_data = flags
                .one("--local-app-data")
                .map(PathBuf::from)
                .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
                .ok_or_else(|| {
                    ErrorEnvelope::new("missing_localappdata", "LOCALAPPDATA is not set", false)
                })?;
            let ch = globals.channel_raw.as_deref().unwrap_or("release");
            let out_dir = flags
                .one("--out-dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join(".local/reports/m3/portable"));
            let receipt = packaging::install(&root, &local_app_data, ch, &out_dir)?;
            print_json(&receipt);
            Ok(ExitCode::SUCCESS)
        }
        "package-uninstall" => {
            let flags = ParsedFlags::parse(
                "package-uninstall",
                &sub_args,
                FlagSpec {
                    value_flags: &["--local-app-data"],
                    ..Default::default()
                },
            )?;
            let local_app_data = flags
                .one("--local-app-data")
                .map(PathBuf::from)
                .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
                .ok_or_else(|| {
                    ErrorEnvelope::new("missing_localappdata", "LOCALAPPDATA is not set", false)
                })?;
            let ch = globals.channel_raw.as_deref().unwrap_or("release");
            packaging::uninstall(&local_app_data, ch)?;
            print_json(&serde_json::json!({
                "status": "uninstalled",
                "channel": ch,
                "data_preserved": true,
            }));
            Ok(ExitCode::SUCCESS)
        }
        "kline" => {
            kline_cmd::run_kline_command(&sub_args, channel_override, cli_data_dir.as_deref())
        }
        "verify-stage" => {
            let flags = ParsedFlags::parse(
                "verify-stage",
                &sub_args,
                FlagSpec {
                    value_flags: &["--stage", "--plan-version"],
                    switches: &["--installer", "--ui-smoke"],
                    ..Default::default()
                },
            )?;
            let stage = flags.one("--stage").unwrap_or_default();
            let plan_ver = flags.one("--plan-version").unwrap_or_default();
            if stage.eq_ignore_ascii_case("M3") && plan_ver == "1.0" {
                run_verify_stage_m3(flags.has("--installer"), flags.has("--ui-smoke"))
            } else {
                Err(ErrorEnvelope::new(
                    "invalid_verify_args",
                    format!(
                        "expected '--stage M3 --plan-version 1.0', got stage='{stage}' plan_version='{plan_ver}'"
                    ),
                    false,
                ))
            }
        }
        other => Err(ErrorEnvelope::new(
            "unknown_subcommand",
            format!("unknown subcommand '{other}'"),
            false,
        )),
    }
}

fn require_identity(text: &str) -> Result<delta_app::InstallIdentity, ErrorEnvelope> {
    delta_app::InstallIdentity::parse(text)
        .filter(|id| *id != delta_app::InstallIdentity::Dev)
        .ok_or_else(|| {
            ErrorEnvelope::new(
                "invalid_identity",
                "expected delta, delta-test or delta-dev-test",
                false,
            )
        })
}

/// M3 installer, update and lifecycle commands (`S-25`..`S-34`).
fn installer_command(sub: &str, sub_args: &[String]) -> Result<ExitCode, ErrorEnvelope> {
    use delta_app::InstallIdentity;
    let root = || env::current_dir().map_err(|e| ErrorEnvelope::new("cwd", e.to_string(), false));
    match sub {
        "package-build" => {
            let flags = ParsedFlags::parse(
                "package-build",
                sub_args,
                FlagSpec {
                    value_flags: &["--identity", "--version", "--out-dir"],
                    ..Default::default()
                },
            )?;
            let root = root()?;
            let identity = require_identity(&flags.required("package-build", "--identity")?)?;
            if !identity.is_test() {
                return Err(ErrorEnvelope::new(
                    "PACKAGE_IDENTITY",
                    "package-build is for isolated tests. Use release-build for the signed desktop package",
                    false,
                ));
            }
            let version = match flags.one("--version") {
                Some(version) => version.to_string(),
                None => installer::default_dev_version(&root, Utc::now())?,
            };
            let dist = flags
                .one("--out-dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join(installer::DIST_DIR));
            let context = installer::PackagingContext::prepare(
                &root,
                &root.join(".local/reports/m3/packages"),
            )?;
            let artifact = context.build(identity, &version, &dist)?;
            let pruned = installer::prune_older_packages(&dist, identity, &artifact.setup_path)?;
            print_json(&serde_json::json!({
                "installer": artifact.setup_path,
                "artifact": artifact,
                "removed_older_installers": pruned,
            }));
            Ok(ExitCode::SUCCESS)
        }
        "install-release" | "install-test" => {
            let flags = ParsedFlags::parse(
                sub,
                sub_args,
                FlagSpec {
                    value_flags: &["--package"],
                    switches: &["--test-identity"],
                    ..Default::default()
                },
            )?;
            let expected = match (sub, flags.has("--test-identity")) {
                ("install-release", false) => InstallIdentity::Release,
                ("install-test", true) => InstallIdentity::DevTest,
                _ => {
                    return Err(ErrorEnvelope::new(
                        "INSTALL_IDENTITY",
                        "Use install-release for local delivery",
                        false,
                    ));
                }
            };
            let root = root()?;
            if expected == InstallIdentity::Release {
                flags.required(sub, "--package")?;
            }
            let package = match flags.one("--package") {
                Some(package) => PathBuf::from(package),
                None => installer::latest_package(&root.join(installer::DIST_DIR), expected)?,
            };
            let log_dir = if expected == InstallIdentity::Release {
                root.join(".local/reports")
            } else if root.join(installer::NSIS_TEMPLATE).is_file() {
                root.join(".local/reports/m3/install-test")
            } else {
                package
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(env::temp_dir)
            };
            let result = installer::install_dev(&package, expected, &log_dir);
            let written = match &result {
                Ok(receipt) => receipt,
                Err(failed) => failed.receipt.as_ref(),
            };
            if std::fs::create_dir_all(&log_dir).is_ok() {
                let _ = std::fs::write(
                    log_dir.join(installer::install_dev_receipt_name(expected)),
                    serde_json::to_vec_pretty(written).unwrap_or_default(),
                );
            }
            let receipt = result.map_err(|failed| failed.error)?;
            print_json(&receipt);
            if let Some(guidance) = &receipt.guidance {
                eprintln!("{sub}: {guidance}");
            }
            Ok(ExitCode::SUCCESS)
        }
        "release-build" => {
            let flags = ParsedFlags::parse(
                "release-build",
                sub_args,
                FlagSpec {
                    value_flags: &["--key-file", "--version", "--out-dir"],
                    switches: &["--test-identity"],
                    ..Default::default()
                },
            )?;
            let root = root()?;
            let identity = if flags.has("--test-identity") {
                InstallIdentity::Test
            } else {
                InstallIdentity::Release
            };
            let key_file = match (flags.one("--key-file"), identity) {
                (Some(path), _) => Some(PathBuf::from(path)),
                (None, InstallIdentity::Release) => None,
                (None, _) => {
                    return Err(ErrorEnvelope::new(
                        "missing_arg",
                        "--test-identity requires --key-file <throw-away key>",
                        false,
                    ));
                }
            };
            let version = match (flags.one("--version"), identity) {
                (Some(version), _) => version.to_string(),
                (None, InstallIdentity::Test) => installer::default_dev_version(&root, Utc::now())?,
                (None, _) => {
                    return Err(ErrorEnvelope::new(
                        "missing_arg",
                        "--version 0.1.N required",
                        false,
                    ));
                }
            };
            let output = flags
                .one("--out-dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join(".local/reports/m3/release"));
            let artifacts =
                installer::release_build(&root, &output, identity, &version, key_file.as_deref())?;
            print_json(&artifacts);
            Ok(ExitCode::SUCCESS)
        }
        "release-verify" => {
            let flags = ParsedFlags::parse(
                "release-verify",
                sub_args,
                FlagSpec {
                    value_flags: &["--dir", "--version"],
                    ..Default::default()
                },
            )?;
            let dir = PathBuf::from(flags.required("release-verify", "--dir")?);
            let version = flags.required("release-verify", "--version")?;
            print_json(&installer::release_verify(&dir, &version)?);
            Ok(ExitCode::SUCCESS)
        }
        "release-rehearse" => {
            ensure_no_extra_args("release-rehearse", sub_args)?;
            let root = root()?;
            print_json(&installer::release_rehearse(&root)?);
            Ok(ExitCode::SUCCESS)
        }
        "release-keygen" => {
            let flags = ParsedFlags::parse(
                "release-keygen",
                sub_args,
                FlagSpec {
                    value_flags: &["--key-file"],
                    ..Default::default()
                },
            )?;
            let key_file = match flags.one("--key-file") {
                Some(path) => PathBuf::from(path),
                None => installer::default_release_key_file()?,
            };
            print_json(&installer::release_keygen(&key_file, &root()?)?);
            Ok(ExitCode::SUCCESS)
        }
        "control" => {
            let command = sub_args
                .first()
                .and_then(|c| delta_app::ControlCommand::parse(c))
                .ok_or_else(|| {
                    ErrorEnvelope::new(
                        "invalid_subcommand",
                        "expected 'control focus|quit-for-update'",
                        false,
                    )
                })?;
            let flags = ParsedFlags::parse(
                "control",
                &sub_args[1..],
                FlagSpec {
                    value_flags: &["--identity", "--timeout-secs"],
                    ..Default::default()
                },
            )?;
            let own = InstallIdentity::current();
            let identity = match flags.one("--identity") {
                Some(text) => require_identity(text)?,
                None => own.ok_or_else(|| {
                    ErrorEnvelope::new("missing_arg", "--identity required", false)
                })?,
            };
            if own.map_or(!identity.is_test(), |own| own != identity) {
                return Err(ErrorEnvelope::new(
                    "CONTROL_IDENTITY",
                    format!("this CLI may not control {}", identity.name()),
                    false,
                ));
            }
            let timeout = flags
                .opt_parsed::<u64>("--timeout-secs", "invalid_integer")?
                .unwrap_or(30)
                .clamp(1, 120);
            let (code, detail) =
                installer::control(identity, command, Duration::from_secs(timeout));
            print_json(&detail);
            Ok(ExitCode::from(code))
        }
        "update-test-source" => {
            let flags = ParsedFlags::parse(
                "update-test-source",
                sub_args,
                FlagSpec {
                    value_flags: &["--release-dir", "--seconds"],
                    ..Default::default()
                },
            )?;
            let directory = PathBuf::from(flags.required("update-test-source", "--release-dir")?);
            let seconds = flags
                .opt_parsed::<u64>("--seconds", "invalid_integer")?
                .unwrap_or(1800)
                .clamp(10, 4 * 3600);
            installer::serve_test_release(&directory, Duration::from_secs(seconds))?;
            Ok(ExitCode::SUCCESS)
        }
        "__migrate-portable" => {
            let flags = ParsedFlags::parse(
                "__migrate-portable",
                sub_args,
                FlagSpec {
                    value_flags: &["--identity", "--install-dir", "--log"],
                    ..Default::default()
                },
            )?;
            let identity = require_identity(flags.one("--identity").unwrap_or_default())?;
            let own = InstallIdentity::current();
            if own.is_some_and(|own| own != identity) || (own.is_none() && !identity.is_test()) {
                return Err(ErrorEnvelope::new(
                    "MIGRATE_IDENTITY",
                    "the migration helper only handles its own identity",
                    false,
                ));
            }
            let directory = PathBuf::from(flags.required("__migrate-portable", "--install-dir")?);
            let result = installer::migrate_portable(&directory, identity);
            if let Some(log) = flags.one("--log").filter(|log| !log.is_empty()) {
                let line = match &result {
                    Ok(report) => serde_json::to_string(report).unwrap_or_default(),
                    Err(error) => format!("{}: {}", error.code, error.message),
                };
                installer::append_setup_log(Path::new(log), &format!("migration {line}"));
            }
            print_json(&result?);
            Ok(ExitCode::SUCCESS)
        }
        _ => unreachable!("dispatch only routes installer commands here"),
    }
}
