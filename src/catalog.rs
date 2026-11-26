//! Discord's public list of detectable applications, cached on disk.

use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const DETECTABLE_URL: &str = "https://discord.com/api/v10/applications/detectable";
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub executables: Vec<Executable>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Executable {
    pub name: String,
    pub os: String,
    #[serde(default)]
    pub is_launcher: bool,
    #[serde(default)]
    pub arguments: Option<String>,
}

fn null_as_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

pub struct Catalog {
    pub games: Vec<Game>,
    pub source: String,
}

/// Where downloaded data and spoof executables live.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Library/Application Support/YoRHa/spoofer")
}

fn cache_path() -> PathBuf {
    data_dir().join("detectable.json")
}

fn cache_age(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

fn download() -> Result<String, String> {
    let resp = ureq::get(DETECTABLE_URL)
        .set("User-Agent", "yorha-spoofer")
        .timeout(Duration::from_secs(60))
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let mut body = String::new();
    resp.into_reader()
        .read_to_string(&mut body)
        .map_err(|e| format!("download failed: {e}"))?;
    Ok(body)
}

fn parse(json: &str) -> Result<Vec<Game>, String> {
    let mut games: Vec<Game> = serde_json::from_str(json).map_err(|e| format!("bad catalog JSON: {e}"))?;
    games.retain(|g| !g.executables.is_empty());
    games.sort_by_cached_key(|g| g.name.to_lowercase());
    Ok(games)
}

/// Load the catalog: a fresh cache wins, otherwise download, falling back to a stale cache.
pub fn load(force_refresh: bool) -> Result<Catalog, String> {
    let path = cache_path();
    let age = cache_age(&path);

    if let Some(age) = age.filter(|a| !force_refresh && *a < MAX_AGE)
        && let Ok(json) = fs::read_to_string(&path)
        && let Ok(games) = parse(&json)
    {
        return Ok(Catalog { games, source: format!("cache ({} old)", fmt_age(age)) });
    }

    match download().and_then(|json| parse(&json).map(|g| (g, json))) {
        Ok((games, json)) => {
            let _ = fs::create_dir_all(data_dir());
            let _ = fs::write(&path, json);
            Ok(Catalog { games, source: "discord.com".into() })
        }
        Err(err) => {
            let json = fs::read_to_string(&path).map_err(|_| err.clone())?;
            let games = parse(&json)?;
            Ok(Catalog { games, source: format!("stale cache, {err}") })
        }
    }
}

fn fmt_age(d: Duration) -> String {
    let m = d.as_secs() / 60;
    if m < 60 { format!("{m}m") } else { format!("{}h", m / 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_drops_games_without_executables_and_sorts_by_name() {
        let json = r#"[
            {"id":"3","name":"zeta","executables":[{"name":"z.exe","os":"win32","is_launcher":false}]},
            {"id":"2","name":"no exes","executables":null,"aliases":null},
            {"id":"1","name":"Alpha","executables":[{"name":">java","os":"darwin","is_launcher":false,"arguments":"Main"}],"aliases":["a"]}
        ]"#;
        let games = parse(json).unwrap();
        assert_eq!(games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["1", "3"]);
        assert_eq!(games[0].executables[0].arguments.as_deref(), Some("Main"));
        assert_eq!(games[0].aliases, ["a"]);
    }

    #[test]
    fn parse_tolerates_missing_optional_fields() {
        let games = parse(r#"[{"id":"1","name":"x","executables":[{"name":"x.exe","os":"win32"}]}]"#).unwrap();
        assert!(!games[0].executables[0].is_launcher);
    }
}
