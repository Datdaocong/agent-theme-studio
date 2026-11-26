//! Multi-call binary entrypoint for AgentTheme Studio (`--mcp`, `--install`, `--uninstall`, `--relaunch`, `--shim`).

mod mcp;
mod relaunch;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use cdp_bridge::{
    clear_active_state, default_active_state_path, inject_theme_all, load_active_state,
    mount_drawer_all, remove_css_all, run_shim, DEFAULT_PORT_END, DEFAULT_PORT_START,
};
use relaunch::TargetApp;
use serde_json::{json, Value};

/// Embedded Shadow DOM Settings Drawer (`assets/drawer.js`).
pub const DRAWER_JS: &str = include_str!("../../../assets/drawer.js");
/// Embedded SKILL.md (`skills/agent-theme-studio/SKILL.md`).
pub const SKILL_MD: &str = include_str!("../../../skills/agent-theme-studio/SKILL.md");

fn print_usage() {
    eprintln!(
        "AgentTheme Studio v{}\n\
         Usage:\n\
         \x20 agent-theme --mcp                         Run MCP JSON-RPC 2.0 server over stdio\n\
         \x20 agent-theme --install                     Install binary, configure Antigravity MCP/skill, and patch shortcuts\n\
         \x20 agent-theme --uninstall                   Remove Antigravity MCP config, skill, shortcut flags, and reset theme\n\
         \x20 agent-theme --relaunch [--app antigravity] [--port <port>] [--open-drawer <tab>]\n\
         \x20 agent-theme --shim <app_path> [args...]   Launch Electron app with CDP, inject active theme, exit(0)",
        env!("CARGO_PKG_VERSION")
    );
}

/// Safely adds or updates `"agent-theme-studio"` in Antigravity's `mcp_config.json`,
/// preserving all other configured MCP servers.
pub fn upsert_antigravity_mcp_config(config_path: &Path, exe_path: &Path) -> Result<(), String> {
    let mut root: Value = if config_path.is_file() {
        let raw = std::fs::read_to_string(config_path)
            .map_err(|e| format!("failed to read '{}': {e}", config_path.display()))?;
        serde_json::from_str(&raw).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };

    if !root.is_object() {
        root = json!({});
    }
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| "invalid root JSON object".to_string())?;
    let servers = root_obj.entry("mcpServers").or_insert_with(|| json!({}));
    if !servers.is_object() {
        *servers = json!({});
    }
    if let Some(map) = servers.as_object_mut() {
        map.insert(
            "agent-theme-studio".to_string(),
            json!({
                "command": exe_path.display().to_string(),
                "args": ["--mcp"]
            }),
        );
    }

    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create '{}': {e}", parent.display()))?;
    }
    let formatted = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("failed to serialize JSON: {e}"))?;
    std::fs::write(config_path, formatted)
        .map_err(|e| format!("failed to write '{}': {e}", config_path.display()))?;
    Ok(())
}

/// Safely removes `"agent-theme-studio"` from Antigravity's `mcp_config.json`.
pub fn remove_antigravity_mcp_config(config_path: &Path) -> Result<bool, String> {
    if !config_path.is_file() {
        return Ok(false);
    }
    let raw = std::fs::read_to_string(config_path)
        .map_err(|e| format!("failed to read '{}': {e}", config_path.display()))?;
    let Ok(mut root) = serde_json::from_str::<Value>(&raw) else {
        return Ok(false);
    };

    let mut removed = false;
    if let Some(servers) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
        if servers.remove("agent-theme-studio").is_some() {
            removed = true;
        }
    }

    if removed {
        let formatted = serde_json::to_string_pretty(&root)
            .map_err(|e| format!("failed to serialize JSON: {e}"))?;
        std::fs::write(config_path, formatted)
            .map_err(|e| format!("failed to write '{}': {e}", config_path.display()))?;
    }
    Ok(removed)
}

fn run_one_click_install() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("failed to locate current exe: {e}"))?;
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| "unable to resolve user home directory".to_string())?;
    let home_dir = PathBuf::from(&home);
    let install_dir = home_dir.join(".agent-theme").join("bin");
    std::fs::create_dir_all(&install_dir)
        .map_err(|e| format!("failed to create '{}': {e}", install_dir.display()))?;
    let dest_exe = install_dir.join("agent-theme.exe");
    if exe != dest_exe && std::fs::copy(&exe, &dest_exe).is_err() && dest_exe.exists() {
        let old_exe = install_dir.join("agent-theme.exe.old");
        let _ = std::fs::remove_file(&old_exe);
        let _ = std::fs::rename(&dest_exe, &old_exe);
        std::fs::copy(&exe, &dest_exe)
            .map_err(|e| format!("failed to copy binary to '{}': {e}", dest_exe.display()))?;
    }
    eprintln!("[agent-theme] installed binary to '{}'", dest_exe.display());

    // Register MCP server in Antigravity's mcp_config.json
    let mcp_config = home_dir
        .join(".gemini")
        .join("config")
        .join("mcp_config.json");
    match upsert_antigravity_mcp_config(&mcp_config, &dest_exe) {
        Ok(()) => eprintln!(
            "[agent-theme] registered 'agent-theme-studio' in '{}'",
            mcp_config.display()
        ),
        Err(err) => eprintln!("[agent-theme] warning updating mcp_config.json: {err}"),
    }

    // Sync embedded SKILL.md to Antigravity skill directories.
    for skill_dir in [
        home_dir
            .join(".gemini")
            .join("antigravity")
            .join("skills")
            .join("agent-theme-studio"),
        home_dir
            .join(".gemini")
            .join("config")
            .join("skills")
            .join("agent-theme-studio"),
    ] {
        if std::fs::create_dir_all(&skill_dir).is_ok() {
            let skill_path = skill_dir.join("SKILL.md");
            if std::fs::write(&skill_path, SKILL_MD).is_ok() {
                eprintln!(
                    "[agent-theme] synced SKILL.md to '{}'",
                    skill_path.display()
                );
            }
        }
    }

    // Patch Windows shortcuts (.lnk) across Desktop, Start Menu, and Taskbar Pinned
    // to keep the original Antigravity.exe TargetPath and append `--remote-debugging-port=9222`.
    if cfg!(target_os = "windows") {
        let ps_script = format!(
            r#"
$shimExe = '{}'
$dirs = @(
  "$env:USERPROFILE\Desktop",
  "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
  "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
)
$wsh = New-Object -ComObject WScript.Shell
$updated = 0
$antigravityExe = "$env:LOCALAPPDATA\Programs\antigravity\Antigravity.exe"

function Set-PortFlag([string]$existingArgs, [int]$port) {{
  $cleaned = ($existingArgs -replace '(?i)--remote-debugging-port=\d+', '').Trim()
  $flag = "--remote-debugging-port=$port"
  if ([string]::IsNullOrWhiteSpace($cleaned)) {{ return $flag }}
  return "$cleaned $flag"
}}

foreach ($d in $dirs) {{
  if (Test-Path $d) {{
    Get-ChildItem -Path $d -Filter "*.lnk" -Recurse -ErrorAction SilentlyContinue | ForEach-Object {{
      try {{
        $sc = $wsh.CreateShortcut($_.FullName)
        $target = $sc.TargetPath
        $args = $sc.Arguments
        $name = $_.Name

        $isAntigravity = ($name -match "(?i)Antigravity") -or ($target -match "(?i)Antigravity\.exe") -or ($args -match "(?i)Antigravity\.exe")
        if (-not $isAntigravity) {{ return }}

        if ($target -eq $shimExe -and $args -match '--shim\s+"?([^"]+)"?') {{
          $recoveredExe = $Matches[1]
          $args = ($args -replace '--shim\s+"?[^"]+"?\s*', '').Trim()
          if (Test-Path $recoveredExe) {{
            $sc.TargetPath = $recoveredExe
            $sc.IconLocation = "$recoveredExe,0"
            $sc.WorkingDirectory = Split-Path $recoveredExe -Parent
          }} elseif (Test-Path $antigravityExe) {{
            $sc.TargetPath = $antigravityExe
            $sc.IconLocation = "$antigravityExe,0"
            $sc.WorkingDirectory = Split-Path $antigravityExe -Parent
          }}
        }} elseif ($target -eq $shimExe -and (Test-Path $antigravityExe)) {{
          $sc.TargetPath = $antigravityExe
          $sc.IconLocation = "$antigravityExe,0"
          $sc.WorkingDirectory = Split-Path $antigravityExe -Parent
        }}

        $sc.Arguments = Set-PortFlag $args 9222
        $sc.Save()
        Write-Output "[agent-theme] patched shortcut: $($_.FullName) -> $($sc.TargetPath) $($sc.Arguments)"
        $updated++
      }} catch {{}}
    }}
  }}
}}

$taskbarDir = "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
$taskbarLnk = Join-Path $taskbarDir "Antigravity.lnk"
if ((Test-Path $taskbarDir) -and (Test-Path $antigravityExe) -and -not (Test-Path $taskbarLnk)) {{
  try {{
    $sc = $wsh.CreateShortcut($taskbarLnk)
    $sc.TargetPath = $antigravityExe
    $sc.Arguments = "--remote-debugging-port=9222"
    $sc.IconLocation = "$antigravityExe,0"
    $sc.WorkingDirectory = Split-Path $antigravityExe -Parent
    $sc.Save()
    Write-Output "[agent-theme] created Taskbar shortcut: $taskbarLnk -> $antigravityExe --remote-debugging-port=9222"
    $updated++
  }} catch {{}}
}}
Write-Output "[agent-theme] total shortcuts patched: $updated"
"#,
            dest_exe.display().to_string().replace('\'', "''")
        );

        if let Ok(output) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &ps_script,
            ])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if !line.trim().is_empty() {
                    eprintln!("{line}");
                }
            }
        }
    }

    // Verify ~/.agent-theme/active.json and live-inject if an active Antigravity window is open.
    if let Ok(state_path) = default_active_state_path() {
        match load_active_state(&state_path) {
            Ok(Some(state)) => {
                let state_json = relaunch::active_state_to_json(Some(&state));
                let summary = inject_theme_all(
                    &state.compiled_css,
                    Some(state.cached_image_path.as_path()),
                    DEFAULT_PORT_START,
                    DEFAULT_PORT_END,
                );
                let _ =
                    mount_drawer_all(DRAWER_JS, &state_json, DEFAULT_PORT_START, DEFAULT_PORT_END);
                eprintln!(
                    "[agent-theme] active.json verified (image='{}', mode={}, blur={}, injected_targets={})",
                    state.image_path.display(),
                    state.mode,
                    state.blur_radius,
                    summary.succeeded
                );
            }
            Ok(None) => {
                let _ = mount_drawer_all(
                    DRAWER_JS,
                    &Value::Null,
                    DEFAULT_PORT_START,
                    DEFAULT_PORT_END,
                );
                eprintln!(
                    "[agent-theme] no active.json found yet at '{}'",
                    state_path.display()
                );
            }
            Err(err) => {
                eprintln!("[agent-theme] warning reading active.json: {err}");
            }
        }
    }

    Ok(())
}

fn run_uninstall() -> Result<(), String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| "unable to resolve user home directory".to_string())?;
    let home_dir = PathBuf::from(&home);

    let mcp_config = home_dir
        .join(".gemini")
        .join("config")
        .join("mcp_config.json");
    if let Ok(true) = remove_antigravity_mcp_config(&mcp_config) {
        eprintln!(
            "[agent-theme] removed 'agent-theme-studio' from '{}'",
            mcp_config.display()
        );
    }

    for skill_dir in [
        home_dir
            .join(".gemini")
            .join("antigravity")
            .join("skills")
            .join("agent-theme-studio"),
        home_dir
            .join(".gemini")
            .join("config")
            .join("skills")
            .join("agent-theme-studio"),
    ] {
        if skill_dir.exists() && std::fs::remove_dir_all(&skill_dir).is_ok() {
            eprintln!("[agent-theme] removed skill dir '{}'", skill_dir.display());
        }
    }

    if cfg!(target_os = "windows") {
        let ps_restore = r#"
$dirs = @(
  "$env:USERPROFILE\Desktop",
  "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
  "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
)
$wsh = New-Object -ComObject WScript.Shell
foreach ($d in $dirs) {
  if (Test-Path $d) {
    Get-ChildItem -Path $d -Filter "*.lnk" -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
      try {
        $sc = $wsh.CreateShortcut($_.FullName)
        $isAntigravity = ($_.Name -match "(?i)Antigravity") -or ($sc.TargetPath -match "(?i)Antigravity\.exe")
        if ($isAntigravity -and $sc.Arguments -match '(?i)--remote-debugging-port=') {
          $sc.Arguments = ($sc.Arguments -replace '(?i)--remote-debugging-port=\d+', '').Trim()
          $sc.Save()
          Write-Output "[agent-theme] restored shortcut: $($_.FullName)"
        }
      } catch {}
    }
  }
}
"#;
        if let Ok(output) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                ps_restore,
            ])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if !line.trim().is_empty() {
                    eprintln!("{line}");
                }
            }
        }
    }

    if let Ok(state_path) = default_active_state_path() {
        let _ = clear_active_state(&state_path);
    }

    let summary = remove_css_all(DEFAULT_PORT_START, DEFAULT_PORT_END);
    eprintln!(
        "[agent-theme] uninstalled and cleared live CSS from {} target(s)",
        summary.succeeded
    );
    Ok(())
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(flag) = args.next() else {
        print_usage();
        return ExitCode::from(2);
    };

    match flag.as_str() {
        "--mcp" => {
            if let Err(err) = mcp::run_stdio_server(DRAWER_JS) {
                eprintln!("[agent-theme] MCP server error: {err:#}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        "--shim" => {
            let Some(app_path_raw) = args.next() else {
                eprintln!("[agent-theme] missing <app_path> after --shim");
                print_usage();
                return ExitCode::from(2);
            };
            let app_path = PathBuf::from(app_path_raw);
            let extra_args: Vec<String> = args.collect();

            let state_path = match default_active_state_path() {
                Ok(p) => p,
                Err(err) => {
                    eprintln!("[agent-theme] failed to resolve active state path: {err}");
                    return ExitCode::FAILURE;
                }
            };

            match run_shim(&app_path, &extra_args, &state_path) {
                Ok(report) => {
                    eprintln!(
                        "[agent-theme] shim launched port={} active_theme={} injected_targets={}",
                        report.port, report.had_active_theme, report.injected_targets
                    );
                    std::process::exit(0);
                }
                Err(err) => {
                    eprintln!("[agent-theme] shim error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        "-h" | "--help" => {
            print_usage();
            ExitCode::SUCCESS
        }
        "--install" => {
            if let Err(err) = run_one_click_install() {
                eprintln!("[agent-theme] install error: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        "--uninstall" => {
            if let Err(err) = run_uninstall() {
                eprintln!("[agent-theme] uninstall error: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        "--relaunch" => {
            let mut app: Option<TargetApp> = None;
            let mut port: Option<u16> = None;
            let mut open_drawer: Option<String> = None;

            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--app" => {
                        let Some(val) = args.next() else {
                            eprintln!("[agent-theme] missing value after --app");
                            return ExitCode::from(2);
                        };
                        app = TargetApp::from_str(&val);
                        if app.is_none() {
                            eprintln!("[agent-theme] unknown app '{val}' (expected antigravity)");
                            return ExitCode::from(2);
                        }
                    }
                    "--port" => {
                        let Some(val) = args.next() else {
                            eprintln!("[agent-theme] missing value after --port");
                            return ExitCode::from(2);
                        };
                        port = val.parse::<u16>().ok();
                        if port.is_none() {
                            eprintln!("[agent-theme] invalid port '{val}'");
                            return ExitCode::from(2);
                        }
                    }
                    "--open-drawer" => {
                        open_drawer = args.next();
                    }
                    other => {
                        eprintln!("[agent-theme] unknown --relaunch option: {other}");
                        return ExitCode::from(2);
                    }
                }
            }

            if let Err(err) = relaunch::run_relaunch(app, port, open_drawer.as_deref(), DRAWER_JS) {
                eprintln!("[agent-theme] relaunch error: {err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        "-V" | "--version" => {
            eprintln!("agent-theme {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("[agent-theme] unknown argument: {other}");
            print_usage();
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn antigravity_mcp_config_upsert_and_remove_preserve_existing_servers() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ats_agy_mcp_test_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("mcp_config.json");

        std::fs::write(
            &config_path,
            r#"{"mcpServers":{"existing-server":{"command":"node","args":["index.js"]}}}"#,
        )
        .unwrap();

        let exe_path = PathBuf::from(r"C:\AgentTheme\agent-theme.exe");
        upsert_antigravity_mcp_config(&config_path, &exe_path).unwrap();

        let updated = std::fs::read_to_string(&config_path).unwrap();
        assert!(updated.contains("existing-server"));
        assert!(updated.contains("agent-theme-studio"));
        assert!(updated.contains("--mcp"));

        let removed = remove_antigravity_mcp_config(&config_path).unwrap();
        assert!(removed);

        let after_remove = std::fs::read_to_string(&config_path).unwrap();
        assert!(after_remove.contains("existing-server"));
        assert!(!after_remove.contains("agent-theme-studio"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
