//! Executable discovery and version probing. Never uses a shell.

use super::*;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Locate the executable: custom path → PATH → well-known install locations.
pub fn resolve_executable(
    name: &str,
    custom: Option<&str>,
) -> Result<(PathBuf, &'static str), String> {
    if let Some(c) = custom.map(str::trim).filter(|c| !c.is_empty()) {
        let p = PathBuf::from(c);
        return if p.is_file() {
            Ok((p, "custom"))
        } else {
            Err(format!("configured path does not exist: {c}"))
        };
    }
    if let Some(p) = which_preferred(name) {
        return Ok((p, "path"));
    }
    for p in known_locations(name) {
        if p.is_file() {
            return Ok((p, "known-location"));
        }
    }
    Err(format!(
        "`{name}` was not found on PATH or in standard install locations"
    ))
}

fn which_preferred(name: &str) -> Option<PathBuf> {
    let all: Vec<PathBuf> = which::which_all(name).ok()?.collect();
    if cfg!(windows) {
        // Prefer native executables, then npm cmd shims. Skip extension-less POSIX shims and .ps1.
        let rank = |p: &PathBuf| match p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("exe") => 0,
            Some("cmd") | Some("bat") => 1,
            _ => 9,
        };
        all.into_iter().filter(|p| rank(p) < 9).min_by_key(rank)
    } else {
        let wsl = running_in_wsl();
        all.into_iter().find(|p| !(wsl && is_windows_drive_path(p)))
    }
}

/// Inside WSL, the Windows PATH is appended to the Linux one: `/mnt/c/…/npm/codex` is a
/// Windows tool (it runs Windows Node through interop, with Windows paths and credentials), not
/// a Linux agent. It is never picked; agents must be installed inside the distribution (B.4).
fn running_in_wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.to_ascii_lowercase().contains("microsoft"))
            .unwrap_or(false)
}

/// `/mnt/<drive letter>/…`: a Windows drive mounted by WSL.
fn is_windows_drive_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    let rest = match s.strip_prefix("/mnt/") {
        Some(r) => r,
        None => return false,
    };
    let mut chars = rest.chars();
    matches!((chars.next(), chars.next()), (Some(c), Some('/')) if c.is_ascii_alphabetic())
}

fn known_locations(name: &str) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if let Some(h) = home_dir() {
        v.push(h.join(".local").join("bin").join(&exe));
        if name == "claude" {
            v.push(h.join(".claude").join("local").join(&exe));
        }
        if !cfg!(windows) {
            v.push(h.join(".npm-global").join("bin").join(name));
        }
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            v.push(
                PathBuf::from(appdata)
                    .join("npm")
                    .join(format!("{name}.cmd")),
            );
        }
    } else {
        v.push(PathBuf::from("/opt/homebrew/bin").join(name));
        v.push(PathBuf::from("/usr/local/bin").join(name));
        v.push(PathBuf::from("/usr/bin").join(name));
    }
    v
}

/// On Windows, npm installs `.cmd` shims. Spawning them requires `cmd.exe`, whose argument
/// quoting is unsafe for arbitrary arguments. We resolve the shim to `node <script>` instead.
/// Returns (program, prefix args).
pub fn spawn_target(exe: &Path) -> (PathBuf, Vec<String>) {
    let is_shim = exe
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !is_shim {
        return (exe.to_path_buf(), vec![]);
    }
    if let Some((node, script)) = parse_npm_shim(exe) {
        return (node, vec![script.to_string_lossy().into_owned()]);
    }
    if let Some(native) = parse_native_shim(exe) {
        return (native, vec![]);
    }
    let comspec = std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cmd.exe"));
    (
        comspec,
        vec!["/d".into(), "/c".into(), exe.to_string_lossy().into_owned()],
    )
}

pub fn parse_npm_shim(shim: &Path) -> Option<(PathBuf, PathBuf)> {
    let text = std::fs::read_to_string(shim).ok()?;
    let dir = shim.parent()?;
    // The shim references several "%dp0%\…" paths (e.g. node.exe); pick the JS entry point.
    let marker = "\"%dp0%\\";
    let script = text.match_indices(marker).find_map(|(i, _)| {
        let rest = &text[i + marker.len()..];
        let rel = &rest[..rest.find('"')?];
        let lower = rel.to_ascii_lowercase();
        if !(lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs")) {
            return None;
        }
        let p = dir.join(rel.replace('\\', std::path::MAIN_SEPARATOR_STR));
        p.is_file().then_some(p)
    })?;
    let local_node = dir.join("node.exe");
    let node = if local_node.is_file() {
        local_node
    } else {
        which::which("node").ok()?
    };
    Some((node, script))
}

/// Whether [`spawn_target`] fell back to `cmd.exe /d /c <shim>`.
pub fn is_cmd_fallback(prefix: &[String]) -> bool {
    prefix.len() == 3 && prefix[0] == "/d" && prefix[1] == "/c"
}

/// Variable holding the quoted `.cmd` launcher for the `cmd.exe` fallback.
pub const CMD_LAUNCHER_VAR: &str = "DEVCOREPILOT_CMD_LAUNCHER";

/// For the `cmd.exe` fallback, refer to the launcher as `%DEVCOREPILOT_CMD_LAUNCHER%` and return
/// that variable, holding the launcher in quotes. When the text after `/c` starts with a quote
/// (a launcher path with a space) and holds more quotes (an argument with a space, such as the
/// session name), `cmd.exe` removes the first and the last quote and runs a broken command;
/// starting with `%`, it keeps every quote, and the variable is expanded once (its `&`, `%` or
/// `^` stay inside the quotes). Paths cannot contain `"` on Windows.
pub fn cmd_launcher_env(prefix: &mut [String]) -> Option<(String, String)> {
    if !is_cmd_fallback(prefix) {
        return None;
    }
    let launcher = std::mem::replace(&mut prefix[2], format!("%{CMD_LAUNCHER_VAR}%"));
    Some((CMD_LAUNCHER_VAR.to_string(), format!("\"{launcher}\"")))
}

/// `cmd.exe` does not follow the usual argument quoting: text with these characters could be
/// read as commands. Arguments going through the fallback must not contain them (B.7); the
/// launch is refused instead (prompts and memory text can contain anything).
pub fn check_cmd_safe(args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a.contains('"')) {
        return Err(CMD_UNSAFE.into());
    }
    check_cmd_internal(args)
}

const CMD_UNSAFE: &str = "this agent's launcher is a .cmd script DevCorePilot cannot run directly, and the prompt or options contain characters cmd.exe would interpret (\" & | < > ^ % ! or a line break). Set the agent's real executable in Settings › Agents, or remove those characters";

/// For DevCorePilot's own fixed arguments (JSON settings, a schema): a `"` only switches
/// cmd.exe's quoting on and off, which matters only around the characters refused here.
pub fn check_cmd_internal(args: &[String]) -> Result<(), String> {
    const UNSAFE: &[char] = &['&', '|', '<', '>', '^', '%', '!', '\r', '\n'];
    if args.iter().any(|a| a.contains(UNSAFE)) {
        return Err(CMD_UNSAFE.into());
    }
    Ok(())
}

/// [`spawn_target`] plus the environment the `cmd.exe` fallback needs ([`cmd_launcher_env`]):
/// every way of running an agent goes through this.
pub fn launch_target(exe: &Path) -> (PathBuf, Vec<String>, Vec<(String, String)>) {
    let (program, mut prefix) = spawn_target(exe);
    let env = cmd_launcher_env(&mut prefix).into_iter().collect();
    (program, prefix, env)
}

/// npm shim of a package whose bin is a native executable (e.g. `opencode-ai`):
/// `"%dp0%\node_modules\…\opencode.exe" %*`. Returns that executable (never `node.exe`).
pub fn parse_native_shim(shim: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(shim).ok()?;
    let dir = shim.parent()?;
    let marker = "\"%dp0%\\";
    text.match_indices(marker).find_map(|(i, _)| {
        let rest = &text[i + marker.len()..];
        let rel = &rest[..rest.find('"')?];
        let lower = rel.to_ascii_lowercase();
        if !lower.ends_with(".exe") || lower == "node.exe" || !lower.starts_with("node_modules") {
            return None;
        }
        let p = dir.join(rel.replace('\\', std::path::MAIN_SEPARATOR_STR));
        p.is_file().then_some(p)
    })
}

/// Run `<exe> --version` with a timeout.
pub fn probe_version(exe: &Path) -> Result<String, String> {
    let (program, mut args, env) = launch_target(exe);
    args.push("--version".into());
    let mut cmd = Command::new(&program);
    cmd.args(&args)
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to run {}: {e}", program.display()))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return Err("`--version` timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("`--version` exited with {}", out.status)
        } else {
            err
        });
    }
    Ok(extract_version(&text).unwrap_or(text))
}

/// "2.1.332 (Claude Code)" → "2.1.332"; "codex-cli 0.159.0" → "0.159.0".
pub fn extract_version(s: &str) -> Option<String> {
    s.split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .find(|t| {
            let t = t.trim_start_matches('v');
            t.split('.').count() >= 2
                && t.split('.')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|t| t.trim_start_matches('v').to_string())
}

pub fn detect(provider: &dyn AgentProvider, custom: Option<&str>) -> ProviderDetection {
    let info = provider.info();
    let mut d = ProviderDetection {
        provider: info.id.as_str().into(),
        ..Default::default()
    };
    match resolve_executable(info.executable_name, custom) {
        Ok((path, source)) => {
            d.path = Some(path.to_string_lossy().into_owned());
            d.source = Some(source.into());
            match probe_version(&path) {
                Ok(v) => {
                    d.installed = true;
                    d.version = Some(v);
                }
                Err(e) => d.error = Some(e),
            }
        }
        Err(e) => d.error = Some(e),
    }
    d.auth_configured = provider.auth_configured();
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_extraction() {
        assert_eq!(
            extract_version("2.1.332 (Claude Code)").as_deref(),
            Some("2.1.332")
        );
        assert_eq!(
            extract_version("codex-cli 0.159.0").as_deref(),
            Some("0.159.0")
        );
        assert_eq!(extract_version("v1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(extract_version("no version"), None);
    }

    #[test]
    fn windows_drives_mounted_by_wsl_are_recognized() {
        assert!(is_windows_drive_path(Path::new(
            "/mnt/c/Users/x/AppData/Roaming/npm/codex"
        )));
        assert!(is_windows_drive_path(Path::new("/mnt/D/tools/claude")));
        assert!(!is_windows_drive_path(Path::new("/mnt/data/bin/claude")));
        assert!(!is_windows_drive_path(Path::new("/usr/local/bin/claude")));
        assert!(!is_windows_drive_path(Path::new(
            "/home/dev/.local/bin/claude"
        )));
    }

    #[test]
    fn custom_path_must_exist() {
        assert!(resolve_executable("claude", Some("/definitely/not/here")).is_err());
    }

    #[test]
    fn npm_shim_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let script_dir = dir.path().join("node_modules/@openai/codex/bin");
        std::fs::create_dir_all(&script_dir).unwrap();
        std::fs::write(script_dir.join("codex.js"), "").unwrap();
        std::fs::write(dir.path().join("node.exe"), "").unwrap();
        let shim = dir.path().join("codex.cmd");
        // Real npm cmd-shim layout: node.exe is referenced before the script.
        std::fs::write(
            &shim,
            "IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*",
        )
        .unwrap();
        let (node, script) = parse_npm_shim(&shim).unwrap();
        assert!(node.ends_with("node.exe"));
        assert!(script.ends_with("codex.js"));
        assert!(
            parse_native_shim(&shim).is_none(),
            "node.exe is not the target"
        );
    }

    /// A launcher in a folder with a space, an argument with a space (the default session name):
    /// the agent receives every argument intact.
    #[cfg(windows)]
    #[test]
    fn cmd_fallback_keeps_quotes_with_a_spaced_launcher_path() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Program Files & Co");
        std::fs::create_dir(&folder).unwrap();
        let shim = folder.join("agent.cmd");
        std::fs::write(
            &shim,
            "@echo off\r\n>\"%~dp0out.txt\" echo [%~1] [%~2] [%~3]\r\n",
        )
        .unwrap();
        let run = |with_var: bool| {
            let _ = std::fs::remove_file(folder.join("out.txt"));
            let (program, mut prefix) = spawn_target(&shim);
            assert!(is_cmd_fallback(&prefix));
            let env: Vec<(String, String)> = if with_var {
                cmd_launcher_env(&mut prefix).into_iter().collect()
            } else {
                Vec::new()
            };
            let args = ["--name", "Claude Code web", "--resume"];
            let status = std::process::Command::new(program)
                .args(prefix.iter().map(String::as_str).chain(args))
                .envs(env)
                .status()
                .unwrap();
            (
                status.success(),
                std::fs::read_to_string(folder.join("out.txt")).unwrap_or_default(),
            )
        };
        let (ok, out) = run(true);
        assert!(ok, "{out}");
        assert_eq!(out.trim(), "[--name] [Claude Code web] [--resume]");
        // What happened before: cmd.exe removed the first and last quote and ran "C:\...\Program".
        let (_, before) = run(false);
        assert_ne!(before.trim(), "[--name] [Claude Code web] [--resume]");
    }

    #[test]
    fn every_launch_of_a_cmd_script_gets_the_launcher_variable() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("agent.cmd");
        std::fs::write(&shim, "@echo off\r\nrem not an npm shim\r\n").unwrap();
        let (_, prefix, env) = launch_target(&shim);
        assert_eq!(prefix[2], format!("%{CMD_LAUNCHER_VAR}%"));
        assert_eq!(
            env,
            vec![(
                CMD_LAUNCHER_VAR.to_string(),
                format!("\"{}\"", shim.display())
            )]
        );
        let exe = dir.path().join("agent.exe");
        let (program, prefix, env) = launch_target(&exe);
        assert_eq!((program, prefix.len(), env.len()), (exe, 0, 0));
        // DevCorePilot's own JSON arguments may hold quotes; user text may not.
        let json = vec![r#"{"disableAllHooks":true}"#.to_string()];
        assert!(check_cmd_internal(&json).is_ok());
        assert!(check_cmd_safe(&json).is_err());
        assert!(check_cmd_internal(&["a & b".to_string()]).is_err());
    }

    #[test]
    fn cmd_fallback_refuses_text_cmd_would_interpret() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("agent.cmd");
        std::fs::write(&shim, "@echo off\r\nrem not an npm shim\r\n").unwrap();
        let (_, prefix) = spawn_target(&shim);
        assert!(is_cmd_fallback(&prefix));
        assert!(check_cmd_safe(&["--model".into(), "sonnet".into()]).is_ok());
        for bad in ["fix \"x\" & calc", "a | b", "%PATH%", "line\nbreak", "hi!"] {
            assert!(check_cmd_safe(&[bad.to_string()]).is_err(), "{bad}");
        }
    }

    #[test]
    fn native_npm_shim_runs_the_executable_directly() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("node_modules/opencode-ai/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("opencode.exe"), "").unwrap();
        let shim = dir.path().join("opencode.cmd");
        // Layout of the opencode-ai 1.19.6 shim.
        std::fs::write(
            &shim,
            "@ECHO off\r\nGOTO start\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\"%dp0%\\node_modules\\opencode-ai\\bin\\opencode.exe\"   %*\r\n",
        )
        .unwrap();
        assert!(parse_npm_shim(&shim).is_none());
        let (program, args) = spawn_target(&shim);
        assert!(program.ends_with("opencode.exe"));
        assert!(args.is_empty());
    }
}
