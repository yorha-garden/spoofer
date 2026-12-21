//! Turning a detectable executable entry into a running stand-in process.
//!
//! Discord's desktop client hands every executable name of every detectable
//! game, win32 and darwin alike, to its native process observer, which matches
//! a running process whose lower-cased path ends with that name. So a copy of
//! `spoof-stub` placed at `<games>/<id>/win64/foo-win64-shipping.exe` is enough
//! for a Windows-only game; macOS does not care about the `.exe` suffix.

use crate::catalog::{Executable, Game, Route, data_dir};
use crate::steam::Library;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct Plan {
    pub game_id: String,
    pub game_name: String,
    pub entry: String,
    /// The executable file that gets created and run.
    pub exe_path: PathBuf,
    /// For darwin `.app` entries: the bundle directory around `exe_path`.
    pub bundle: Option<PathBuf>,
    pub args: Vec<String>,
    pub route: Route,
}

pub fn games_root() -> PathBuf {
    data_dir().join("games")
}

/// Rank entries: the auto-pick is the lowest rank that plans cleanly.
/// Non-launchers first (a launcher does not count as playing), then plain
/// paths, then `.app` bundles, then exact-name (`>name`) entries.
pub fn rank(exe: &Executable) -> u8 {
    let mut r = 0;
    if exe.is_launcher {
        r += 10;
    }
    if exe.name.starts_with('>') {
        r += 3;
    } else if exe.os == "darwin" && exe.name.ends_with(".app") {
        r += 2;
    } else if exe.os != "win32" {
        r += 1;
    }
    r
}

/// Index of the executable entry to use when the user has not picked one.
pub fn auto_pick(game: &Game) -> Option<usize> {
    let mut idx: Vec<usize> = (0..game.executables.len()).collect();
    idx.sort_by_key(|&i| rank(&game.executables[i]));
    idx.into_iter().find(|&i| plan(game, i).is_ok())
}

fn safe_components(name: &str) -> Result<Vec<String>, String> {
    if name.contains('\\') || name.contains('\0') {
        return Err("contains a backslash or NUL".into());
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return Err("has an empty, '.' or '..' path component".into());
    }
    if parts.iter().any(|p| p.len() > 255) {
        return Err("has a path component longer than 255 bytes".into());
    }
    Ok(parts.into_iter().map(str::to_owned).collect())
}

pub fn selected_plan(game: &Game, index: Option<usize>) -> Result<Plan, String> {
    let route = game.route();
    let (entry, bundle) = match route {
        Route::Desktop => {
            return plan(game, index.or_else(|| auto_pick(game)).ok_or("no usable executable entry for this game")?);
        }
        _ if index.is_some() => return Err(format!("{} has no executable entries to choose from.", game.name)),
        Route::SteamId(id) => (format!("Steam ID {id}"), format!("steamapps/common/yorha{id}/YoRHa.app")),
        Route::Registered => ("Registered Games".to_owned(), "YoRHa.app".to_owned()),
    };
    let bundle = games_root().join(sanitize_id(&game.id)?).join(bundle);
    Ok(Plan {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        entry,
        exe_path: bundle.join("Contents/MacOS/YoRHa"),
        bundle: Some(bundle),
        args: Vec::new(),
        route,
    })
}

pub fn plan(game: &Game, index: usize) -> Result<Plan, String> {
    let exe = game.executables.get(index).ok_or("no such executable entry")?;
    let root = games_root().join(sanitize_id(&game.id)?);
    let args: Vec<String> =
        exe.arguments.as_deref().map(|a| a.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();

    let (exe_path, bundle) = if let Some(base) = exe.name.strip_prefix('>') {
        // Exact process-name match, usually paired with required arguments.
        let parts = safe_components(base)?;
        if parts.len() != 1 {
            return Err("exact-name entry is not a bare file name".into());
        }
        (root.join(&parts[0]), None)
    } else {
        let parts = safe_components(&exe.name)?;
        let last = parts.last().unwrap();
        if exe.os == "darwin" && last.ends_with(".app") && last.len() > 4 {
            let bundle: PathBuf = parts.iter().fold(root.clone(), |p, c| p.join(c));
            let stem = &last[..last.len() - 4];
            (bundle.join("Contents/MacOS").join(stem), Some(bundle))
        } else {
            (parts.iter().fold(root.clone(), |p, c| p.join(c)), None)
        }
    };

    // Lexical containment: every component above was checked, but keep the
    // upstream's last-minute guard anyway.
    if !exe_path.starts_with(&root) || exe_path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("refusing path outside {}", root.display()));
    }
    Ok(Plan {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        entry: exe.name.clone(),
        exe_path,
        bundle,
        args,
        route: Route::Desktop,
    })
}

fn sanitize_id(id: &str) -> Result<&str, String> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        Ok(id)
    } else {
        Err(format!("unexpected application id {id:?}"))
    }
}

/// The stub binary shipped next to this executable.
pub fn stub_path() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("cannot locate self: {e}"))?;
    let stub = me.with_file_name("spoof-stub");
    if stub.is_file() { Ok(stub) } else { Err(format!("spoof-stub not found at {}", stub.display())) }
}

/// Create the stand-in executable (and bundle, for `.app` entries).
pub fn materialize(plan: &Plan) -> Result<(), String> {
    let stub = stub_path()?;
    let dir = plan.exe_path.parent().ok_or("executable has no parent directory")?;
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    // Symlink guard: the real directory must still be under the games root.
    let real_root = fs::canonicalize(games_root()).map_err(|e| e.to_string())?;
    let real_dir = fs::canonicalize(dir).map_err(|e| e.to_string())?;
    if !real_dir.starts_with(&real_root) {
        return Err(format!("{} resolves outside {}", dir.display(), real_root.display()));
    }

    place_copy(&stub, &plan.exe_path)?;

    if let Some(bundle) = &plan.bundle {
        write_info_plist(bundle, plan)?;
    }
    Ok(())
}

/// Make `dst` an executable byte-for-byte copy of `src`, replacing it when the
/// contents differ. Length alone is not enough: a rebuilt stub can keep the
/// same size, which would leave a stale stand-in in place.
fn place_copy(src: &Path, dst: &Path) -> Result<(), String> {
    let bytes = fs::read(src).map_err(|e| format!("read stub: {e}"))?;
    if fs::read(dst).ok().as_deref() != Some(bytes.as_slice()) {
        // Copy rather than link: Discord reads the path of the running image,
        // and a hard link's reported name is not guaranteed.
        let tmp = dst.with_extension("yorha-tmp");
        fs::write(&tmp, &bytes).map_err(|e| format!("copy stub: {e}"))?;
        fs::rename(&tmp, dst).map_err(|e| format!("place stub: {e}"))?;
    }
    fs::set_permissions(dst, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn write_info_plist(bundle: &Path, plan: &Plan) -> Result<(), String> {
    let exec = plan.exe_path.file_name().unwrap().to_string_lossy();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>{}</string>
  <key>CFBundleIdentifier</key><string>dev.yorha.spoofer.stub.{}</string>
  <key>CFBundleName</key><string>{}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
</dict>
</plist>
"#,
        xml_escape(&exec),
        plan.game_id,
        xml_escape(&plan.game_name),
    );
    let path = bundle.join("Contents/Info.plist");
    fs::write(&path, plist).map_err(|e| format!("write {}: {e}", path.display()))
}

pub struct Running {
    pub plan: Plan,
    child: Child,
    pub started: Instant,
    _library: Option<Library>,
}

impl Running {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// `Some(status)` once the stand-in has exited on its own.
    pub fn exited(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            Ok(None) => None,
            Err(e) => Some(e.to_string()),
        }
    }

    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn start(plan: Plan, show_window: bool) -> Result<Running, String> {
    materialize(&plan)?;
    let library = match plan.route {
        Route::SteamId(id) => Some(Library::open(&games_root().join(&plan.game_id), id)?),
        _ => None,
    };
    let child = Command::new(&plan.exe_path)
        .args(&plan.args)
        .current_dir(plan.exe_path.parent().unwrap())
        .env("YORHA_SPOOF_TITLE", &plan.game_name)
        .env("YORHA_SPOOF_WINDOW", if show_window { "1" } else { "0" })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", plan.exe_path.display()))?;
    Ok(Running { plan, child, started: Instant::now(), _library: library })
}

pub fn fmt_elapsed(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe(name: &str, os: &str, launcher: bool, args: Option<&str>) -> Executable {
        Executable { name: name.into(), os: os.into(), is_launcher: launcher, arguments: args.map(Into::into) }
    }

    fn game(exes: Vec<Executable>) -> Game {
        Game {
            id: "123".into(),
            name: "Test Game".into(),
            executables: exes,
            aliases: vec![],
            stores: Default::default(),
        }
    }

    #[test]
    fn win32_path_lands_under_the_game_folder() {
        let g = game(vec![exe("win64/foo-win64-shipping.exe", "win32", false, None)]);
        let p = plan(&g, 0).unwrap();
        assert!(p.exe_path.ends_with("games/123/win64/foo-win64-shipping.exe"));
        assert!(p.bundle.is_none());
        assert!(p.args.is_empty());
    }

    #[test]
    fn darwin_app_entry_becomes_a_bundle() {
        let g = game(vec![exe("_retail_/world of warcraft.app", "darwin", false, None)]);
        let p = plan(&g, 0).unwrap();
        let bundle = p.bundle.unwrap();
        assert!(bundle.ends_with("games/123/_retail_/world of warcraft.app"));
        assert_eq!(p.exe_path, bundle.join("Contents/MacOS/world of warcraft"));
    }

    #[test]
    fn exact_name_entry_keeps_its_arguments() {
        let g = game(vec![exe(">java", "darwin", false, Some("net.minecraft.client.main.Main"))]);
        let p = plan(&g, 0).unwrap();
        assert!(p.exe_path.ends_with("games/123/java"));
        assert_eq!(p.args, vec!["net.minecraft.client.main.Main"]);
    }

    #[test]
    fn unsafe_names_are_rejected() {
        for bad in ["../evil.exe", "a/../../b.exe", "/abs.exe", "a//b.exe", "a\\b.exe", "./x.exe", ">a/b"] {
            let g = game(vec![exe(bad, "win32", false, None)]);
            assert!(plan(&g, 0).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn tilde_and_dots_inside_names_are_fine_on_macos() {
        let g = game(vec![exe("oh...sir! the insult simulator/ohsir.exe", "win32", false, None)]);
        assert!(plan(&g, 0).is_ok());
        let g = game(vec![exe("selene ~apoptosis~/selene.exe", "win32", false, None)]);
        assert!(plan(&g, 0).is_ok());
    }

    #[test]
    fn non_numeric_ids_are_rejected() {
        let mut g = game(vec![exe("a.exe", "win32", false, None)]);
        g.id = "../123".into();
        assert!(plan(&g, 0).is_err());
    }

    #[test]
    fn auto_pick_prefers_non_launcher_win32_paths() {
        let g = game(vec![
            exe("launcher.exe", "win32", true, None),
            exe(">hl2_osx", "darwin", false, Some("-game hl2")),
            exe("game.app", "darwin", false, None),
            exe("bin/game.exe", "win32", false, None),
        ]);
        assert_eq!(auto_pick(&g), Some(3));
    }

    #[test]
    fn auto_pick_skips_unusable_entries() {
        let g = game(vec![exe("../bad.exe", "win32", false, None), exe("good.app", "darwin", false, None)]);
        assert_eq!(auto_pick(&g), Some(1));
    }

    #[test]
    fn place_copy_replaces_a_same_length_stale_stub() {
        let dir = std::env::temp_dir().join(format!("yorha-place-copy-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("stub"), dir.join("game.exe"));
        fs::write(&src, b"new stub").unwrap();
        fs::write(&dst, b"old stub").unwrap();

        place_copy(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new stub");
        assert_eq!(fs::metadata(&dst).unwrap().permissions().mode() & 0o777, 0o755);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn store_routes_use_a_fixed_bundle_and_refuse_entry_choices() {
        let mut g = game(vec![]);
        let p = selected_plan(&g, None).unwrap();
        assert_eq!(p.route, Route::Registered);
        assert!(p.bundle.as_ref().unwrap().ends_with("games/123/YoRHa.app"));
        assert_eq!(p.exe_path, p.bundle.unwrap().join("Contents/MacOS/YoRHa"));
        assert!(selected_plan(&g, Some(0)).is_err());

        g.id = "../123".into();
        assert!(selected_plan(&g, None).is_err());
    }

    #[test]
    fn elapsed_formatting() {
        assert_eq!(fmt_elapsed(0), "00:00:00");
        assert_eq!(fmt_elapsed(3725), "01:02:05");
    }
}
