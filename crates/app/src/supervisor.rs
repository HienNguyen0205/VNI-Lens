//! Sidecar process supervisor: resolve command, spawn, wait for health, monitor,
//! restart with backoff, and publish status to the webview.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use vni_copilot_core::{Health, MarketDataProvider};
use vni_copilot_data::{
    CacheTtl, RateLimitConfig, RateLimiter, ResilientProvider, RetryConfig, SidecarClient,
};

use crate::state::{AppState, SidecarStatus};

pub const STATUS_EVENT: &str = "sidecar-status";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub envs: Vec<(String, String)>,
}

pub struct ResolveCtx<'a> {
    pub exe_dir: &'a Path,
    pub resource_dir: Option<&'a Path>,
    pub dev_sidecar_dir: &'a Path,
    pub env: &'a (dyn Fn(&str) -> Option<String> + Send + Sync),
    pub path_var: Option<String>,
    pub path_sep: char,
}

fn sidecar_binary_name() -> &'static str {
    if cfg!(windows) {
        "vn-copilot-sidecar.exe"
    } else {
        "vn-copilot-sidecar"
    }
}

fn find_on_dirs(dirs: &[Option<&Path>]) -> Option<PathBuf> {
    dirs.iter()
        .flatten()
        .map(|d| d.join(sidecar_binary_name()))
        .find(|p| p.is_file())
}

fn find_python(ctx: &ResolveCtx, sidecar_dir: &Path) -> Option<String> {
    if let Some(p) = (ctx.env)("VN_COPILOT_PYTHON") {
        if Path::new(&p).is_file() {
            return Some(p);
        }
    }
    let venv_rel: &[&str] = if cfg!(windows) {
        &["Scripts/python.exe", "Scripts/python"]
    } else {
        &["bin/python3", "bin/python"]
    };
    for rel in venv_rel {
        let candidate = sidecar_dir.join(".venv").join(rel);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    if let Some(path_var) = &ctx.path_var {
        let names: &[&str] = if cfg!(windows) {
            &["python.exe", "python3.exe"]
        } else {
            &["python3", "python"]
        };
        for dir in path_var.split(ctx.path_sep) {
            let dir = dir.trim().trim_matches('"');
            if dir.is_empty() {
                continue;
            }
            for name in names {
                let candidate = Path::new(dir).join(name);
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    if cfg!(windows) {
        if let Some(local) = (ctx.env)("LOCALAPPDATA") {
            for ver in ["Python314", "Python313", "Python312", "Python311"] {
                let candidate = Path::new(&local)
                    .join("Programs")
                    .join("Python")
                    .join(ver)
                    .join("python.exe");
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

/// Decide what to run. Pure apart from filesystem/env lookups so it can be unit tested.
pub fn resolve_command(
    ctx: &ResolveCtx<'_>,
    port: u16,
    token: &str,
    demo: bool,
    sources: Option<&str>,
    secrets: &[(String, String)],
) -> Result<CommandSpec, vni_copilot_core::CoreError> {
    let mut envs: Vec<(String, String)> = vec![
        ("VN_COPILOT_TOKEN".into(), token.to_string()),
        ("VN_COPILOT_PORT".into(), port.to_string()),
        (
            "VN_COPILOT_DEMO".into(),
            if demo { "1" } else { "0" }.to_string(),
        ),
        ("PYTHONUNBUFFERED".into(), "1".into()),
        ("PYTHONIOENCODING".into(), "utf-8".into()),
    ];
    if let Some(sources) = sources {
        envs.push(("VN_COPILOT_SOURCES".into(), sources.to_string()));
    }
    for (k, v) in secrets {
        envs.push((k.clone(), v.clone()));
    }

    // 1. Explicit override.
    if let Some(bin) = (ctx.env)("VN_COPILOT_SIDECAR_BIN") {
        let path = PathBuf::from(bin);
        if !path.is_file() {
            return Err(vni_copilot_core::CoreError::Config(format!(
                "VN_COPILOT_SIDECAR_BIN không tồn tại: {}",
                path.display()
            )));
        }
        return Ok(CommandSpec {
            program: path.to_string_lossy().into_owned(),
            args: vec![
                "--host".into(),
                "127.0.0.1".into(),
                "--port".into(),
                port.to_string(),
            ],
            cwd: None,
            envs,
        });
    }

    // 2. Packaged sidecar binary next to the app executable or in the resource dir.
    if let Some(bin) = find_on_dirs(&[Some(ctx.exe_dir), ctx.resource_dir]) {
        return Ok(CommandSpec {
            program: bin.to_string_lossy().into_owned(),
            args: vec![
                "--host".into(),
                "127.0.0.1".into(),
                "--port".into(),
                port.to_string(),
            ],
            cwd: None,
            envs,
        });
    }

    // 3. Development fallback: run the Python module from the repo's `sidecar/` folder.
    if ctx.dev_sidecar_dir.join("app").join("main.py").is_file() {
        if let Some(python) = find_python(ctx, ctx.dev_sidecar_dir) {
            return Ok(CommandSpec {
                program: python,
                args: vec![
                    "-m".into(),
                    "app.main".into(),
                    "--host".into(),
                    "127.0.0.1".into(),
                    "--port".into(),
                    port.to_string(),
                ],
                cwd: Some(ctx.dev_sidecar_dir.to_path_buf()),
                envs,
            });
        }
    }

    Err(vni_copilot_core::CoreError::Config(format!(
        "Không tìm thấy sidecar: không có {} cạnh ứng dụng, không có VN_COPILOT_SIDECAR_BIN, và không chạy được sidecar/app/main.py bằng Python.",
        sidecar_binary_name()
    )))
}

fn resolve_ctx(app: &AppHandle) -> ResolveCtxOwned {
    fn getenv(key: &str) -> Option<String> {
        std::env::var(key).ok()
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let resource_dir = app.path().resource_dir().ok();
    let dev_sidecar_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("sidecar");
    ResolveCtxOwned {
        exe_dir,
        resource_dir,
        dev_sidecar_dir,
        env: getenv,
        path_var: std::env::var("PATH").ok(),
    }
}

/// Owns the paths needed by [`ResolveCtx`] and hands out a borrowed view.
struct ResolveCtxOwned {
    exe_dir: PathBuf,
    resource_dir: Option<PathBuf>,
    dev_sidecar_dir: PathBuf,
    env: fn(&str) -> Option<String>,
    path_var: Option<String>,
}

impl ResolveCtxOwned {
    fn as_ctx(&self) -> ResolveCtx<'_> {
        ResolveCtx {
            exe_dir: &self.exe_dir,
            resource_dir: self.resource_dir.as_deref(),
            dev_sidecar_dir: &self.dev_sidecar_dir,
            env: &self.env as &(dyn Fn(&str) -> Option<String> + Send + Sync),
            path_var: self.path_var.clone(),
            path_sep: if cfg!(windows) { ';' } else { ':' },
        }
    }
}

fn pipe_logs<R: AsyncRead + Unpin + Send + 'static>(stream: R, label: &'static str) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if label == "stderr" {
                tracing::warn!(target: "sidecar", "{line}");
            } else {
                tracing::info!(target: "sidecar", "{line}");
            }
        }
    });
}

fn publish(app: &AppHandle, state: &AppState, status: SidecarStatus) {
    state.set_sidecar_status(status.clone());
    let _ = app.emit(STATUS_EVENT, status);
}

async fn sleep_or_restart(state: &AppState, duration: Duration) {
    tokio::select! {
        _ = tokio::time::sleep(duration) => {}
        _ = state.restart.notified() => {}
    }
}

async fn child_exited(state: &AppState) -> bool {
    let mut guard = state.child.lock().await;
    match guard.as_mut() {
        Some(child) => !matches!(child.try_wait(), Ok(None)),
        None => true,
    }
}

async fn wait_for_health(
    state: &AppState,
    base_url: &str,
    token: &str,
    timeout: Duration,
) -> Option<Health> {
    let deadline = tokio::time::Instant::now() + timeout;
    let client = SidecarClient::with_timeout(base_url, token, Duration::from_secs(2)).ok()?;
    loop {
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        if child_exited(state).await {
            return None;
        }
        if let Ok(health) = client.health().await {
            return Some(health);
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            _ = state.restart.notified() => return None,
        }
    }
}

pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let mut attempt: u32 = 0;
    let mut backoff = Duration::from_secs(1);

    loop {
        attempt += 1;
        let ctx_owned = resolve_ctx(&app);
        let ctx = ctx_owned.as_ctx();

        let launch = match state.prepare_launch().await {
            Ok(l) => l,
            Err(err) => {
                publish(
                    &app,
                    &state,
                    SidecarStatus::failed(attempt, false, err.user_message()),
                );
                sleep_or_restart(&state, Duration::from_secs(5)).await;
                continue;
            }
        };
        publish(&app, &state, SidecarStatus::starting(attempt, launch.demo));

        let spec = match resolve_command(
            &ctx,
            launch.port,
            &launch.token,
            launch.demo,
            launch.sources.as_deref(),
            &launch.secrets,
        ) {
            Ok(s) => s,
            Err(err) => {
                tracing::error!(error = %err, "cannot resolve sidecar command");
                publish(
                    &app,
                    &state,
                    SidecarStatus::failed(attempt, launch.demo, err.user_message()),
                );
                sleep_or_restart(&state, Duration::from_secs(8)).await;
                continue;
            }
        };

        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .envs(spec.envs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                let message = format!("Không khởi động được sidecar ({}): {err}", spec.program);
                tracing::error!("{message}");
                publish(
                    &app,
                    &state,
                    SidecarStatus::failed(attempt, launch.demo, message),
                );
                sleep_or_restart(&state, backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        tracing::info!(program = %spec.program, port = launch.port, demo = launch.demo, "sidecar spawned");
        if let Some(stdout) = child.stdout.take() {
            pipe_logs(stdout, "stdout");
        }
        if let Some(stderr) = child.stderr.take() {
            pipe_logs(stderr, "stderr");
        }
        *state.child.lock().await = Some(child);

        let base_url = format!("http://127.0.0.1:{}", launch.port);
        let health =
            wait_for_health(&state, &base_url, &launch.token, Duration::from_secs(45)).await;
        let Some(health) = health else {
            state.set_provider(None);
            state.local.set_provider(None);
            state.kill_child().await;
            publish(
                &app,
                &state,
                SidecarStatus::restarting(
                    attempt,
                    launch.demo,
                    Some("Sidecar không phản hồi health-check, đang khởi động lại…".into()),
                ),
            );
            sleep_or_restart(&state, backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
            continue;
        };

        match SidecarClient::with_timeout(&base_url, &launch.token, Duration::from_secs(25)) {
            Ok(client) => {
                let provider = ResilientProvider::new(
                    client,
                    RateLimiter::new(RateLimitConfig::default()),
                    RetryConfig::default(),
                    CacheTtl::default(),
                );
                let provider = Arc::new(provider);
                state.set_provider(Some(provider.clone()));
                state
                    .local
                    .set_provider(Some(provider as Arc<dyn MarketDataProvider>));
            }
            Err(err) => {
                publish(
                    &app,
                    &state,
                    SidecarStatus::failed(attempt, launch.demo, err.user_message()),
                );
                state.kill_child().await;
                sleep_or_restart(&state, backoff).await;
                continue;
            }
        }
        backoff = Duration::from_secs(1);
        publish(
            &app,
            &state,
            SidecarStatus::ready(attempt, launch.demo, health, launch.port),
        );

        // Monitor loop.
        let mut failures = 0u32;
        let restart_requested = loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(5)) => {
                    if child_exited(&state).await {
                        tracing::warn!("sidecar process exited");
                        break false;
                    }
                    let check = SidecarClient::with_timeout(&base_url, &launch.token, Duration::from_secs(3));
                    match check {
                        Ok(c) => match c.health().await {
                            Ok(_) => failures = 0,
                            Err(err) => {
                                failures += 1;
                                tracing::warn!(failures, error = %err, "sidecar health check failed");
                                if failures >= 3 { break false; }
                            }
                        },
                        Err(_) => break false,
                    }
                }
                _ = state.restart.notified() => break true,
            }
        };

        state.set_provider(None);
        state.local.set_provider(None);
        state.kill_child().await;
        let reason = if restart_requested {
            "Đang khởi động lại sidecar theo cài đặt mới…"
        } else {
            "Sidecar dừng, đang khởi động lại…"
        };
        publish(
            &app,
            &state,
            SidecarStatus::restarting(attempt, launch.demo, Some(reason.into())),
        );
        tracing::info!(restart_requested, "sidecar stopping before restart");
        if restart_requested {
            // Fast restart after a settings/key change, but give the OS a moment to free the port.
            sleep_or_restart(&state, Duration::from_millis(150)).await;
            backoff = Duration::from_secs(1);
        } else {
            sleep_or_restart(&state, backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vni-sup-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"stub").unwrap();
    }

    #[test]
    fn packaged_binary_next_to_exe_wins_over_dev_fallback() {
        let root = temp_dir("exe");
        let exe_dir = root.join("bin");
        let dev = root.join("sidecar");
        touch(&exe_dir.join(sidecar_binary_name()));
        touch(&dev.join("app").join("main.py"));
        let env: HashMap<String, String> = HashMap::new();
        let ctx = ResolveCtx {
            exe_dir: &exe_dir,
            resource_dir: None,
            dev_sidecar_dir: &dev,
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let spec = resolve_command(
            &ctx,
            9001,
            "tok",
            false,
            Some("fhsc,ssi"),
            &[("FHSC_API_KEY".into(), "k".into())],
        )
        .unwrap();
        assert!(spec.program.ends_with(sidecar_binary_name()));
        assert_eq!(spec.args, vec!["--host", "127.0.0.1", "--port", "9001"]);
        assert!(spec.cwd.is_none());
        let envs: HashMap<_, _> = spec.envs.into_iter().collect();
        assert_eq!(envs["VN_COPILOT_TOKEN"], "tok");
        assert_eq!(envs["VN_COPILOT_PORT"], "9001");
        assert_eq!(envs["VN_COPILOT_DEMO"], "0");
        assert_eq!(envs["VN_COPILOT_SOURCES"], "fhsc,ssi");
        assert_eq!(envs["FHSC_API_KEY"], "k");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resource_dir_binary_is_used_when_exe_dir_has_none() {
        let root = temp_dir("res");
        let exe_dir = root.join("bin");
        let res_dir = root.join("resources");
        std::fs::create_dir_all(&exe_dir).unwrap();
        touch(&res_dir.join(sidecar_binary_name()));
        let env: HashMap<String, String> = HashMap::new();
        let ctx = ResolveCtx {
            exe_dir: &exe_dir,
            resource_dir: Some(&res_dir),
            dev_sidecar_dir: &root.join("nope"),
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let spec = resolve_command(&ctx, 9002, "t", true, None, &[]).unwrap();
        assert_eq!(
            PathBuf::from(&spec.program),
            res_dir.join(sidecar_binary_name())
        );
        let envs: HashMap<_, _> = spec.envs.into_iter().collect();
        assert_eq!(envs["VN_COPILOT_DEMO"], "1");
        assert!(!envs.contains_key("VN_COPILOT_SOURCES"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn explicit_bin_env_overrides_everything() {
        let root = temp_dir("explicit");
        let exe_dir = root.join("bin");
        let custom = root.join("custom-sidecar.exe");
        touch(&exe_dir.join(sidecar_binary_name()));
        touch(&custom);
        let mut env: HashMap<String, String> = HashMap::new();
        env.insert(
            "VN_COPILOT_SIDECAR_BIN".into(),
            custom.to_string_lossy().into_owned(),
        );
        let ctx = ResolveCtx {
            exe_dir: &exe_dir,
            resource_dir: None,
            dev_sidecar_dir: &root.join("nope"),
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let spec = resolve_command(&ctx, 9003, "t", false, None, &[]).unwrap();
        assert_eq!(PathBuf::from(&spec.program), custom);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dev_fallback_prefers_sidecar_venv_python() {
        let root = temp_dir("dev");
        let exe_dir = root.join("bin");
        let dev = root.join("sidecar");
        std::fs::create_dir_all(&exe_dir).unwrap();
        touch(&dev.join("app").join("main.py"));
        let venv_python = if cfg!(windows) {
            dev.join(".venv/Scripts/python.exe")
        } else {
            dev.join(".venv/bin/python3")
        };
        touch(&venv_python);
        let env: HashMap<String, String> = HashMap::new();
        let ctx = ResolveCtx {
            exe_dir: &exe_dir,
            resource_dir: None,
            dev_sidecar_dir: &dev,
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let spec = resolve_command(&ctx, 9004, "t", true, None, &[]).unwrap();
        assert_eq!(PathBuf::from(&spec.program), venv_python);
        assert_eq!(spec.cwd.as_deref(), Some(dev.as_path()));
        assert_eq!(spec.args[0..2], ["-m", "app.main"]);
        assert!(spec.args.contains(&"9004".to_string()));
        assert_eq!(
            spec.envs
                .iter()
                .find(|(k, _)| k == "PYTHONIOENCODING")
                .unwrap()
                .1,
            "utf-8"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_sidecar_is_a_config_error() {
        let root = temp_dir("missing");
        let exe_dir = root.join("bin");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let env: HashMap<String, String> = HashMap::new();
        let ctx = ResolveCtx {
            exe_dir: &exe_dir,
            resource_dir: None,
            dev_sidecar_dir: &root.join("nope"),
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let err = resolve_command(&ctx, 9005, "t", true, None, &[]).unwrap_err();
        assert!(err.user_message().contains("Không tìm thấy sidecar"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bad_explicit_bin_is_reported() {
        let root = temp_dir("badbin");
        let mut env: HashMap<String, String> = HashMap::new();
        env.insert(
            "VN_COPILOT_SIDECAR_BIN".into(),
            root.join("nope.exe").to_string_lossy().into_owned(),
        );
        let ctx = ResolveCtx {
            exe_dir: &root,
            resource_dir: None,
            dev_sidecar_dir: &root,
            env: &|k| env.get(k).cloned(),
            path_var: None,
            path_sep: ';',
        };
        let err = resolve_command(&ctx, 9006, "t", true, None, &[]).unwrap_err();
        assert!(err.user_message().contains("VN_COPILOT_SIDECAR_BIN"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
