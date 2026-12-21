//! Discord Phoenix's Registered Games list, for games with no desktop entry.
//!
//! Phoenix stores Registered Games as `overrides` in
//! `discord/phoenix/device_prefs.json` (`libdiscord.games`, a JSON string). An
//! override maps the lower-cased path of a running `.app` to an application ID,
//! so the detector reports that app as the game. Phoenix reads the file only at
//! startup and writes it back on exit, so it must be edited while Discord is quit.

use crate::catalog::data_dir;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use serde_json::{Map, Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DISCORD_BUNDLE_ID: &str = "com.hnc.Discord";
const GAMES_KEY: &str = "libdiscord.games";
const QUIT_TIMEOUT: Duration = Duration::from_secs(30);

fn prefs_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/Application Support/discord/phoenix/device_prefs.json")
}

/// The `exe_path` Phoenix records for a running bundle.
fn exe_key(bundle: &Path) -> String {
    bundle.to_string_lossy().to_lowercase()
}

/// Whether Discord already maps this stand-in bundle to `app_id`.
pub fn is_registered(bundle: &Path, app_id: &str) -> bool {
    let Ok(text) = fs::read_to_string(prefs_path()) else { return false };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else { return false };
    has_override(&doc, &exe_key(bundle), app_id)
}

fn games(doc: &Value) -> Option<Value> {
    serde_json::from_str(doc.get(GAMES_KEY)?.as_str()?).ok()
}

fn has_override(doc: &Value, exe: &str, app_id: &str) -> bool {
    games(doc).and_then(|g| g.get("overrides").and_then(Value::as_object).cloned()).is_some_and(|overrides| {
        overrides.values().any(|o| {
            o.get("exe_path").and_then(Value::as_str) == Some(exe)
                && o.get("application_id").and_then(Value::as_str) == Some(app_id)
        })
    })
}

/// Add (or replace) the Registered Games entry for `exe` in a parsed `device_prefs.json`.
fn add_override(doc: &mut Value, exe: &str, app_id: &str, name: &str, now: u64) -> Result<(), String> {
    let root = doc.as_object_mut().ok_or("Discord's device_prefs.json is not a JSON object")?;
    let mut games = match root.get(GAMES_KEY) {
        Some(Value::String(s)) => serde_json::from_str(s).map_err(|e| format!("bad {GAMES_KEY} value: {e}"))?,
        Some(_) => return Err(format!("{GAMES_KEY} is not a string")),
        None => json!({ "seen": [], "overrides": {}, "detection_off": [] }),
    };
    let games_obj = games.as_object_mut().ok_or_else(|| format!("{GAMES_KEY} is not an object"))?;

    let overrides = games_obj.entry("overrides").or_insert_with(|| Value::Object(Map::new()));
    let overrides = overrides.as_object_mut().ok_or("overrides is not an object")?;
    overrides.retain(|_, o| o.get("exe_path").and_then(Value::as_str) != Some(exe));
    overrides.insert(
        format!("{exe}:{name}"),
        json!({
            "exe_path": exe,
            "cmdline": "",
            "name": name,
            "application_id": app_id,
            "last_focused": now,
            "added": true,
        }),
    );

    // A stand-in that was switched off in Discord's settings would stay hidden.
    if let Some(Value::Array(off)) = games_obj.get_mut("detection_off") {
        let prefix = format!("file://{exe}/:");
        off.retain(|v| !v.as_str().is_some_and(|s| s.starts_with(&prefix)));
    }

    let encoded = serde_json::to_string(&games).map_err(|e| e.to_string())?;
    root.insert(GAMES_KEY.into(), Value::String(encoded));
    Ok(())
}

/// Add the stand-in to Discord's Registered Games. Quits Discord first when it is
/// running and opens it again afterwards. Returns whether Discord was restarted.
pub fn register(bundle: &Path, app_id: &str, name: &str) -> Result<bool, String> {
    let prefs = prefs_path();
    if !prefs.is_file() {
        return Err("Registered Games needs Discord's desktop client. Open Discord once, then try again.".into());
    }
    let was_running = quit_discord()?;
    let result = write_override(&prefs, &exe_key(bundle), app_id, name);
    if was_running {
        // Reopen even if the write failed, so the user is not left without Discord.
        let reopened = Command::new("open").args(["-g", "-b", DISCORD_BUNDLE_ID]).status();
        if result.is_ok() && !reopened.is_ok_and(|s| s.success()) {
            return Err("Registered the game, but could not reopen Discord. Open it yourself.".into());
        }
    }
    result.map(|()| was_running)
}

fn write_override(prefs: &Path, exe: &str, app_id: &str, name: &str) -> Result<(), String> {
    // Phoenix keeps a lock file next to its prefs; hold it while editing.
    let lock_path = prefs.with_extension("json.lock");
    let lock = File::options().create(true).append(true).open(&lock_path).map_err(|e| e.to_string())?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("Discord is still using its settings file. Quit Discord, then try again.".into());
    }

    let original = fs::read(prefs).map_err(|e| format!("read {}: {e}", prefs.display()))?;
    let mut doc: Value =
        serde_json::from_slice(&original).map_err(|e| format!("Discord's device_prefs.json is not valid JSON: {e}"))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    add_override(&mut doc, exe, app_id, name, now)?;
    let updated = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;

    let backup = data_dir().join("discord-device_prefs.backup.json");
    fs::create_dir_all(data_dir()).map_err(|e| e.to_string())?;
    fs::write(&backup, &original).map_err(|e| format!("back up Discord settings: {e}"))?;

    let tmp = prefs.with_extension("json.yorha-tmp");
    let mut file = File::create(&tmp).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    let written = file.write_all(&updated).and_then(|()| file.sync_all());
    if let Err(e) = written.and_then(|()| fs::rename(&tmp, prefs)) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write {}: {e}", prefs.display()));
    }
    Ok(())
}

/// Pids of running Discord main processes (Phoenix and the classic client).
/// `NSRunningApplication.processIdentifier` reads -1 outside an AppKit run loop,
/// so look the processes up by executable path instead.
fn discord_pids() -> Vec<libc::pid_t> {
    let mut pids = vec![0 as libc::pid_t; 8192];
    let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    pids.retain(|&pid| {
        let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        len > 0 && buf[..len as usize].ends_with(b"/Discord.app/Contents/MacOS/Discord")
    });
    pids
}

/// Ask Discord to quit, like Cmd-Q, and wait until it has. Returns whether it was running.
fn quit_discord() -> Result<bool, String> {
    let pids = discord_pids();
    if pids.is_empty() {
        return Ok(false);
    }
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(DISCORD_BUNDLE_ID));
    for app in apps.iter() {
        app.terminate();
    }
    // Poll the pids: NSRunningApplication only refreshes on the main run loop.
    let deadline = Instant::now() + QUIT_TIMEOUT;
    while pids.iter().any(|&p| unsafe { libc::kill(p, 0) } == 0) {
        if Instant::now() >= deadline {
            return Err("Discord did not quit within 30 seconds. Quit it yourself, then try again.".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/users/a/library/application support/yorha/spoofer/games/1445160676522856458/yorha.app";

    fn prefs(games: Value) -> Value {
        json!({ "BrowserHandoffStore": "false", GAMES_KEY: serde_json::to_string(&games).unwrap() })
    }

    #[test]
    fn adds_an_override_and_keeps_everything_else() {
        let mut doc = prefs(json!({
            "seen": [{ "exe_path": "/other.app", "application_id": "1" }],
            "overrides": { "/mine.app:Mine": { "exe_path": "/mine.app", "name": "Mine", "added": true } },
            "detection_off": ["file:///roblox.exe/:ROBLOX", format!("file://{EXE}/:Grand Theft Auto VI")],
        }));
        add_override(&mut doc, EXE, "1445160676522856458", "Grand Theft Auto VI", 7).unwrap();

        assert_eq!(doc["BrowserHandoffStore"], "false");
        let games = games(&doc).unwrap();
        assert_eq!(games["seen"][0]["application_id"], "1");
        assert_eq!(games["detection_off"], json!(["file:///roblox.exe/:ROBLOX"]));
        let entry = &games["overrides"][format!("{EXE}:Grand Theft Auto VI")];
        assert_eq!(entry["exe_path"], EXE);
        assert_eq!(entry["application_id"], "1445160676522856458");
        assert_eq!(entry["name"], "Grand Theft Auto VI");
        assert_eq!(entry["added"], true);
        assert_eq!(entry["last_focused"], 7);
        assert_eq!(games["overrides"]["/mine.app:Mine"]["name"], "Mine");
        assert!(has_override(&doc, EXE, "1445160676522856458"));
        assert!(!has_override(&doc, EXE, "1"));
    }

    #[test]
    fn replaces_an_earlier_entry_for_the_same_stand_in() {
        let mut doc = prefs(json!({
            "overrides": { format!("{EXE}:Old name"): { "exe_path": EXE, "name": "Old name", "added": true } },
        }));
        add_override(&mut doc, EXE, "42", "New name", 1).unwrap();
        let games = games(&doc).unwrap();
        let keys: Vec<_> = games["overrides"].as_object().unwrap().keys().collect();
        assert_eq!(keys, [&format!("{EXE}:New name")]);
    }

    #[test]
    fn creates_the_games_value_when_discord_has_none() {
        let mut doc = json!({ "BrowserHandoffStore": "false" });
        add_override(&mut doc, EXE, "42", "Game", 1).unwrap();
        assert!(has_override(&doc, EXE, "42"));
        assert_eq!(games(&doc).unwrap()["seen"], json!([]));
    }

    #[test]
    fn refuses_unexpected_shapes() {
        assert!(add_override(&mut json!([]), EXE, "42", "Game", 1).is_err());
        assert!(add_override(&mut json!({ GAMES_KEY: 5 }), EXE, "42", "Game", 1).is_err());
        assert!(add_override(&mut json!({ GAMES_KEY: "not json" }), EXE, "42", "Game", 1).is_err());
    }

    #[test]
    fn stand_in_paths_are_lower_cased_like_phoenix_records_them() {
        assert_eq!(exe_key(Path::new("/Users/A/Games/YoRHa.app")), "/users/a/games/yorha.app");
    }
}
