//! Detached Graceful Relaunch and startup auto-injection for Google Antigravity.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use cdp_bridge::{
    default_active_state_path, discover_targets, inject_theme_all, load_active_state,
    mount_drawer_all, open_drawer_all, wait_for_document_complete, ActiveThemeState,
    DEFAULT_PORT_END, DEFAULT_PORT_START,
};
use serde_json::{json, Value};

pub const ANTIGRAVITY_PORT: u16 = 9222;

const RELAUNCH_WAIT_TIMEOUT: Duration = Duration::from_secs(15);
const READY_STATE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetApp {
    Antigravity,
}

impl TargetApp {
    pub fn from_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "agy" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
        }
    }

    pub const fn process_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
        }
    }

    pub const fn default_port(self) -> u16 {
        match self {
            Self::Antigravity => ANTIGRAVITY_PORT,
        }
    }
}

pub fn active_state_to_json(state: Option<&ActiveThemeState>) -> Value {
    state.map_or(Value::Null, |s| {
        json!({
            "image_path": s.image_path,
            "mode": s.mode,
            "blur_radius": s.blur_radius,
            "chat_opacity": s.chat_opacity,
            "code_opacity": s.code_opacity,
            "code_theme": s.code_theme,
            "accent_hex": s.accent_hex,
            "surface_tint_rgba": s.surface_tint_rgba,
            "text_primary": s.text_primary,
            "text_muted": s.text_muted,
        })
    })
}

/// Injects `~/.agent-theme/active.json` if present, or mounts the Shadow DOM Drawer
/// (and `Ctrl+Shift+T` shortcut) if no theme is active yet.
pub fn apply_active_state_and_mount_drawer(
    drawer_js: &str,
    state_path: &Path,
    port_start: u16,
    port_end: u16,
) -> (bool, usize) {
    match load_active_state(state_path) {
        Ok(Some(state)) => {
            let summary = inject_theme_all(
                &state.compiled_css,
                Some(state.cached_image_path.as_path()),
                port_start,
                port_end,
            );
            (true, summary.succeeded)
        }
        Ok(None) => {
            let summary = mount_drawer_all(drawer_js, &Value::Null, port_start, port_end);
            (false, summary.succeeded)
        }
        Err(_) => (false, 0),
    }
}

/// Spawns a background thread when `--mcp` starts so any already-open (or starting)
/// Antigravity window immediately receives `active.json` and the `Ctrl+Shift+T` drawer shortcut.
pub fn spawn_startup_auto_inject(drawer_js: &'static str, active_state_path: PathBuf) {
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let targets = discover_targets(DEFAULT_PORT_START, DEFAULT_PORT_END);
            if !targets.is_empty() {
                for target in &targets {
                    if let Some(ws_url) = target.web_socket_debugger_url.as_deref() {
                        let _ = wait_for_document_complete(ws_url, Duration::from_millis(1500));
                    }
                }
                let (had_theme, injected) = apply_active_state_and_mount_drawer(
                    drawer_js,
                    &active_state_path,
                    DEFAULT_PORT_START,
                    DEFAULT_PORT_END,
                );
                eprintln!(
                    "[agent-theme] mcp startup auto-sync: had_active_theme={had_theme} targets_updated={injected}"
                );
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(400));
        }
    });
}

/// Detects running Google Antigravity on Windows and resolves its executable path.
pub fn detect_running_app() -> Option<(TargetApp, PathBuf)> {
    if !cfg!(target_os = "windows") {
        return None;
    }

    let ps = r#"
$procs = Get-Process -Name Antigravity -ErrorAction SilentlyContinue | Where-Object { $_.Path }
$first = $procs | Select-Object -First 1
if ($first) {
  Write-Output "$($first.ProcessName)|$($first.Path)"
}
"#;
    if let Ok(output) = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps])
        .output()
    {
        let line = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if let Some((name, path)) = line.split_once('|') {
            if let Some(app) = TargetApp::from_str(name) {
                let exe = PathBuf::from(path.trim());
                if exe.is_file() {
                    return Some((app, exe));
                }
            }
        }
    }

    fallback_app_exe(TargetApp::Antigravity).map(|p| (TargetApp::Antigravity, p))
}

fn fallback_app_exe(app: TargetApp) -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let base = PathBuf::from(&local_app_data).join("Programs");
    let candidates = match app {
        TargetApp::Antigravity => vec![
            base.join("antigravity").join("Antigravity.exe"),
            base.join("Antigravity").join("Antigravity.exe"),
        ],
    };
    candidates.into_iter().find(|p| p.exists())
}

fn resolve_app_exe(app: TargetApp) -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        let ps = format!(
            "Get-Process -Name '{}' -ErrorAction SilentlyContinue | Where-Object {{ $_.Path }} | Select-Object -First 1 -ExpandProperty Path",
            app.process_name()
        );
        if let Ok(output) = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .output()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() {
                let exe = PathBuf::from(path);
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    fallback_app_exe(app)
}

/// Checks if Antigravity (`9222`) is currently running without its CDP debug port open,
/// and triggers a detached Graceful Relaunch if needed.
pub fn relaunch_running_apps_missing_cdp(open_drawer_tab: Option<&str>) -> Vec<(TargetApp, u16)> {
    let mut relaunched = Vec::new();
    if !cfg!(target_os = "windows") {
        return relaunched;
    }

    if !discover_targets(ANTIGRAVITY_PORT, ANTIGRAVITY_PORT).is_empty() {
        return relaunched;
    }

    let ps = "[bool](Get-Process -Name Antigravity -ErrorAction SilentlyContinue)";
    let ag_running = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps])
        .output()
        .ok()
        .is_some_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .eq_ignore_ascii_case("true")
        });

    if ag_running {
        if let Ok(pair) = spawn_detached_relaunch(
            Some(TargetApp::Antigravity),
            Some(ANTIGRAVITY_PORT),
            open_drawer_tab,
        ) {
            relaunched.push(pair);
        }
    }

    relaunched
}

/// Spawns `agent-theme.exe --relaunch ...` in a fully detached background process
/// so it survives the parent app closing during Graceful Relaunch.
pub fn spawn_detached_relaunch(
    app: Option<TargetApp>,
    port: Option<u16>,
    open_drawer_tab: Option<&str>,
) -> Result<(TargetApp, u16), String> {
    let detected = detect_running_app();
    let target_app = app
        .or_else(|| detected.as_ref().map(|(a, _)| *a))
        .unwrap_or(TargetApp::Antigravity);
    let target_port = port.unwrap_or_else(|| target_app.default_port());

    let exe = std::env::current_exe().map_err(|e| format!("failed to locate current exe: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--relaunch")
        .arg("--app")
        .arg(target_app.as_str())
        .arg("--port")
        .arg(target_port.to_string());
    if let Some(tab) = open_drawer_tab {
        cmd.arg("--open-drawer").arg(tab);
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }

    cmd.spawn()
        .map_err(|e| format!("failed to spawn detached relaunch: {e}"))?;

    Ok((target_app, target_port))
}

/// Executes the Graceful Relaunch sequence for Antigravity:
/// 1. Waits briefly so the MCP caller can flush its JSON-RPC response.
/// 2. Gracefully closes Antigravity windows (falling back to force-stop if hung).
/// 3. Relaunches `Antigravity.exe` with `--remote-debugging-port=<port>`.
/// 4. Waits for CDP targets, injects `active.json`, and optionally opens the Shadow DOM Drawer.
pub fn run_relaunch(
    app: Option<TargetApp>,
    port: Option<u16>,
    open_drawer_tab: Option<&str>,
    drawer_js: &str,
) -> Result<(), String> {
    thread::sleep(Duration::from_millis(600));

    let detected = detect_running_app();
    let target_app = app
        .or_else(|| detected.as_ref().map(|(a, _)| *a))
        .unwrap_or(TargetApp::Antigravity);
    let target_port = port.unwrap_or_else(|| target_app.default_port());

    let exe_path = resolve_app_exe(target_app)
        .or_else(|| detected.map(|(_, p)| p))
        .ok_or_else(|| {
            format!(
                "unable to locate executable for '{}'",
                target_app.process_name()
            )
        })?;

    if cfg!(target_os = "windows") {
        let proc_name = target_app.process_name();
        let ps_close = format!(
            r#"
$name = '{proc_name}'
$procs = Get-Process -Name $name -ErrorAction SilentlyContinue
if ($procs) {{
  $procs | ForEach-Object {{ try {{ [void]$_.CloseMainWindow() }} catch {{}} }}
  $deadline = (Get-Date).AddSeconds(3)
  while ((Get-Date) -lt $deadline) {{
    $alive = Get-Process -Name $name -ErrorAction SilentlyContinue
    if (-not $alive) {{ break }}
    Start-Sleep -Milliseconds 150
  }}
  $still = Get-Process -Name $name -ErrorAction SilentlyContinue
  if ($still) {{
    $still | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400
  }}
}}
"#
        );
        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &ps_close,
            ])
            .output();
    }

    let mut launch = Command::new(&exe_path);
    launch.arg(format!("--remote-debugging-port={target_port}"));
    launch.stdin(Stdio::null());
    launch.stdout(Stdio::null());
    launch.stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        launch.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    launch
        .spawn()
        .map_err(|e| format!("failed to relaunch '{}': {e}", exe_path.display()))?;

    let deadline = Instant::now() + RELAUNCH_WAIT_TIMEOUT;
    let discovered = loop {
        let targets = discover_targets(target_port, DEFAULT_PORT_END);
        if !targets.is_empty() {
            break targets;
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for CDP port {target_port} after relaunching '{}'",
                exe_path.display()
            ));
        }
        thread::sleep(Duration::from_millis(100));
    };

    for target in &discovered {
        if let Some(ws_url) = target.web_socket_debugger_url.as_deref() {
            let _ = wait_for_document_complete(ws_url, READY_STATE_TIMEOUT);
        }
    }

    let state_path = default_active_state_path().map_err(|e| e.to_string())?;
    let (had_theme, injected) =
        apply_active_state_and_mount_drawer(drawer_js, &state_path, target_port, DEFAULT_PORT_END);

    if let Some(tab) = open_drawer_tab {
        let state = load_active_state(&state_path).ok().flatten();
        let state_json = active_state_to_json(state.as_ref());
        let _ = open_drawer_all(
            drawer_js,
            Some(tab),
            &state_json,
            target_port,
            DEFAULT_PORT_END,
        );
    }

    eprintln!(
        "[agent-theme] relaunched '{}' on port={} active_theme={} injected_targets={}",
        exe_path.display(),
        target_port,
        had_theme,
        injected
    );

    Ok(())
}
