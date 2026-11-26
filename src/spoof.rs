//! Turning a detectable executable entry into a running stand-in process.
//!
//! Discord's desktop client hands every executable name of every detectable
//! game, win32 and darwin alike, to its native process observer, which matches
//! a running process whose lower-cased path ends with that name. So a copy of
//! `spoof-stub` placed at `<games>/<id>/win64/foo-win64-shipping.exe` is enough
//! for a Windows-only game; macOS does not care about the `.exe` suffix.

use crate::catalog::{Executable, Game, data_dir};
use std::path::{Component, PathBuf};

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

pub fn plan(game: &Game, index: usize) -> Result<Plan, String> {
    let exe = game.executables.get(index).ok_or("no such executable entry")?;
    let root = games_root().join(sanitize_id(&game.id)?);
    let args: Vec<String> = exe
        .arguments
        .as_deref()
        .map(|a| a.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();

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
    })
}

fn sanitize_id(id: &str) -> Result<&str, String> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        Ok(id)
    } else {
        Err(format!("unexpected application id {id:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe(name: &str, os: &str, launcher: bool, args: Option<&str>) -> Executable {
        Executable { name: name.into(), os: os.into(), is_launcher: launcher, arguments: args.map(Into::into) }
    }

    fn game(exes: Vec<Executable>) -> Game {
        Game { id: "123".into(), name: "Test Game".into(), executables: exes, aliases: vec![] }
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
}
