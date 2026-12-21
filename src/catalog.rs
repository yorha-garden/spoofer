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
    #[serde(default, rename = "third_party_skus", deserialize_with = "store_ids")]
    pub stores: StoreIds,
}

#[derive(Debug, Clone, Default)]
pub struct StoreIds {
    pub xbox: Vec<String>,
    steam: Option<u32>,
}

fn store_ids<'de, D: serde::Deserializer<'de>>(d: D) -> Result<StoreIds, D::Error> {
    #[derive(Deserialize)]
    struct Sku<'a> {
        #[serde(borrow)]
        distributor: Option<&'a str>,
        id: Option<String>,
    }

    let skus: Vec<Sku<'de>> = null_as_default(d)?;
    let mut ids = StoreIds::default();
    for sku in skus {
        let Some(id) = sku.id else { continue };
        match sku.distributor {
            Some("xbox") if !id.trim().is_empty() => ids.xbox.push(id),
            Some("steam") if ids.steam.is_none() && id.bytes().all(|b| b.is_ascii_digit()) => {
                ids.steam = id.parse().ok().filter(|&n| n != 0);
            }
            _ => {}
        }
    }
    Ok(ids)
}

/// How a stand-in gets Discord's desktop detector to report the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Route {
    /// A copy of the stub at one of the game's executable paths.
    Desktop,
    /// A stub in a temporary Steam library, found through the game's Steam ID.
    SteamId(u32),
    /// A stub added to Discord's Registered Games list (console-only listings).
    Registered,
}

impl Game {
    pub fn route(&self) -> Route {
        match self.stores.steam {
            _ if !self.executables.is_empty() => Route::Desktop,
            Some(id) => Route::SteamId(id),
            None => Route::Registered,
        }
    }

    fn has_xbox_id(&self, id: &str) -> bool {
        self.stores.xbox.iter().any(|sku| sku.eq_ignore_ascii_case(id))
    }

    /// Names and aliases use substring search; store and application IDs are exact.
    pub fn matches(&self, lower: &str) -> bool {
        lower.is_empty()
            || self.id == lower
            || self.has_xbox_id(lower)
            || self.name.to_lowercase().contains(lower)
            || self.aliases.iter().any(|a| a.to_lowercase().contains(lower))
    }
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

impl Catalog {
    pub fn target(&self, target: &str) -> Option<&Game> {
        let target = target.trim();
        self.games
            .iter()
            .find(|g| g.id == target)
            .or_else(|| self.games.iter().find(|g| g.has_xbox_id(target)))
            .or_else(|| {
                let lower = target.to_lowercase();
                self.games.iter().find(|g| g.name.to_lowercase() == lower)
            })
    }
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
    resp.into_reader().read_to_string(&mut body).map_err(|e| format!("download failed: {e}"))?;
    Ok(body)
}

fn parse(json: &str) -> Result<Vec<Game>, String> {
    let mut games: Vec<Game> = serde_json::from_str(json).map_err(|e| format!("bad catalog JSON: {e}"))?;
    games.retain(|g| !g.executables.is_empty() || !g.stores.xbox.is_empty());
    // Exact names prefer desktop entries, then Steam IDs, then Registered Games.
    games.sort_by_cached_key(|g| (g.name.to_lowercase(), g.route()));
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
    fn parse_drops_games_without_executables_or_xbox_ids_and_sorts_by_name() {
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
    fn xbox_lookup_preserves_all_ids_but_does_not_invent_an_executable() {
        let games = parse(
            r#"[
                {"id":"1","name":"Halo 5: Guardians","aliases":["H5"],"executables":null,
                 "third_party_skus":[{"distributor":"xbox","id":"BRRC2BP0G9P0"},
                                     {"distributor":"xbox","id":"BTFM6JRRSSTM"},
                                     {"distributor":"steam","id":"../12345"}]},
                {"id":"2","name":"Other","third_party_skus":[{"distributor":"steam","id":"12345"}]},
                {"id":"3","name":"Missing","third_party_skus":null},
                {"id":"4","name":"Empty","third_party_skus":[{"distributor":"xbox","id":null}]}
            ]"#,
        )
        .unwrap();
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!(game.route(), Route::Registered);
        assert_eq!(game.stores.xbox, ["BRRC2BP0G9P0", "BTFM6JRRSSTM"]);
        assert!(game.matches("halo 5") && game.matches("h5") && game.matches("btfm6jrrsstm"));
        assert!(!game.matches("12345") && !game.matches("brrc2bp0g9p1"));
    }

    #[test]
    fn routes_prefer_desktop_then_steam_then_registered_games() {
        let games = parse(
            r#"[
                {"id":"1","name":"Forza Horizon 6","third_party_skus":[
                    {"distributor":"steam","id":"2483190"},{"distributor":"xbox","id":"9NDBXSJFP7DH"}]},
                {"id":"2","name":"Grand Theft Auto VI","third_party_skus":[{"distributor":"xbox","id":"9NL3WWNZLZZN"}]},
                {"id":"3","name":"Desktop","executables":[{"name":"game.exe","os":"win32"}],
                 "third_party_skus":[{"distributor":"steam","id":"100"}]}
            ]"#,
        )
        .unwrap();
        let cat = Catalog { games, source: String::new() };
        assert_eq!(cat.target("9ndbxsjfp7dh").unwrap().route(), Route::SteamId(2483190));
        assert_eq!(cat.target("Grand Theft Auto VI").unwrap().route(), Route::Registered);
        assert_eq!(cat.target("Desktop").unwrap().route(), Route::Desktop);
    }

    #[test]
    fn same_name_prefers_desktop_but_ids_select_the_exact_listing() {
        let games = parse(
            r#"[
                {"id":"1","name":"Example","third_party_skus":[{"distributor":"xbox","id":"ABC"}]},
                {"id":"2","name":"EXAMPLE","third_party_skus":[{"distributor":"xbox","id":"DEF"}],
                 "executables":[{"name":"example.exe","os":"win32"}]}
            ]"#,
        )
        .unwrap();
        let cat = Catalog { games, source: String::new() };
        assert_eq!(cat.target("Example").unwrap().id, "2");
        assert_eq!(cat.target("def").unwrap().executables[0].name, "example.exe");
        assert_eq!(cat.target(" abc ").unwrap().id, "1");
        assert_eq!(cat.target("1").unwrap().route(), Route::Registered);
    }

    #[test]
    fn parse_tolerates_missing_optional_fields() {
        let games = parse(r#"[{"id":"1","name":"x","executables":[{"name":"x.exe","os":"win32"}]}]"#).unwrap();
        assert!(!games[0].executables[0].is_launcher);
    }
}
