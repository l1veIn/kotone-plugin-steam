//! 本机的 Steam：装在哪、有哪些库、装了哪些游戏、哪个账号、每个游戏玩了多久。只读文件，不联网、不写任何东西。
//!
//! 读的文件（README 里也列了）：
//! - `steamapps/libraryfolders.vdf`：有哪些库；
//! - `<库>/steamapps/appmanifest_<appid>.acf`：装了的游戏（名字、文件夹、大小、最后更新）；
//! - `config/loginusers.vdf`：最近登录的是哪个账号（只用它的号，不读、不交出账号名和昵称）；
//! - `userdata/<账号>/config/localconfig.vdf`：每个游戏的 `Playtime`（分钟）、`Playtime2wks`、`LastPlayed`
//!   （这份文件里还有好友、聊天这些东西，读的时候顺带解析了，只留这三项）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::vdf::{self, Obj};

/// SteamID64 = 这个数 + 账号号（32 位）。
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// 不算游戏的 appid：Steamworks Common Redistributables（每台装了 Steam 的电脑都有，是运行库）。
const NOT_GAMES: &[u32] = &[228980];

/// 测试和特殊安装用：设了就只看这个目录（不再看注册表，免得测试读到真的 Steam）。
pub const ENV_STEAM_DIR: &str = "STEAM_DIR";
/// 成就名字用哪种语言（Steam 的语言名：`schinese`、`english`……）；不设就照 Steam 客户端自己的语言。
pub const ENV_LANGUAGE: &str = "STEAM_LANGUAGE";

/// 一个找到的 Steam。
#[derive(Debug, Clone)]
pub struct Steam {
    pub root: PathBuf,
    /// 成就名字按这个顺序找语言。
    pub languages: Vec<String>,
}

/// 一个装了的游戏（appmanifest 里的）。
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub appid: u32,
    pub name: String,
    pub install_path: PathBuf,
    pub library: PathBuf,
    pub size_bytes: u64,
    /// 最后更新（Unix 秒，0 = 不知道）。
    pub last_updated: u64,
    /// 装完了（`StateFlags` 有“已完整安装”那一位）；没有就是在下载或更新。
    pub fully_installed: bool,
}

/// 一个游戏的时长（localconfig 里的）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Play {
    pub minutes: u64,
    pub two_weeks_minutes: u64,
    /// 最近玩（Unix 秒，0 = 没有）。
    pub last_played: u64,
}

/// 合起来的一个游戏：装了的、玩过的，或者两样都有。
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub appid: u32,
    /// 装了的用 appmanifest 里的名字；没装的不知道名字（之后可能从成就的缓存里补）。
    pub name: Option<String>,
    pub installed: Option<Installed>,
    pub play: Option<Play>,
}

impl Game {
    pub fn last_played(&self) -> u64 {
        self.play.map(|p| p.last_played).unwrap_or(0)
    }

    pub fn minutes(&self) -> u64 {
        self.play.map(|p| p.minutes).unwrap_or(0)
    }

    /// 给人看的名字：不知道就写 appid。
    pub fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("appid {}", self.appid))
    }
}

/// 一次读到的全部。
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// 最近登录的账号号（没有账号 = None：没有时长、没有成就）。
    pub account: Option<u32>,
    pub games: BTreeMap<u32, Game>,
}

/// 找 Steam：设了 `STEAM_DIR` 就只用它；不然看注册表，再看常见的位置。
pub fn locate() -> Result<Steam, String> {
    let languages = languages(std::env::var(ENV_LANGUAGE).ok().or_else(registry_language));
    if let Some(dir) = std::env::var_os(ENV_STEAM_DIR).filter(|d| !d.is_empty()) {
        let root = PathBuf::from(dir);
        return if root.join("steamapps").is_dir() {
            Ok(Steam { root, languages })
        } else {
            Err(format!(
                "{ENV_STEAM_DIR} 指向的 {} 不是 Steam 的目录（里面没有 steamapps）",
                root.display()
            ))
        };
    }
    candidates()
        .into_iter()
        .find(|root| root.join("steamapps").is_dir())
        .map(|root| Steam { root, languages })
        .ok_or_else(|| "这台电脑上没找到 Steam（注册表里没有，常见的位置也没有）".to_string())
}

/// 语言顺序：Steam 自己的语言 → 简体中文 → 英文（去重）。
fn languages(preferred: Option<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for lang in preferred
        .into_iter()
        .chain(["schinese".to_string(), "english".to_string()])
    {
        let lang = lang.trim().to_ascii_lowercase();
        if !lang.is_empty() && !out.contains(&lang) {
            out.push(lang);
        }
    }
    out
}

#[cfg(windows)]
fn registry(key: &str, name: &str) -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let (hive, path) = key.split_once('\\')?;
    let hive = match hive {
        "HKCU" => RegKey::predef(HKEY_CURRENT_USER),
        _ => RegKey::predef(HKEY_LOCAL_MACHINE),
    };
    hive.open_subkey(path)
        .ok()?
        .get_value::<String, _>(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
}

#[cfg(windows)]
fn registry_language() -> Option<String> {
    registry(r"HKCU\Software\Valve\Steam", "Language")
}

#[cfg(not(windows))]
fn registry_language() -> Option<String> {
    None
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = registry(r"HKCU\Software\Valve\Steam", "SteamPath") {
        out.push(PathBuf::from(p));
    }
    for key in [
        r"HKLM\SOFTWARE\WOW6432Node\Valve\Steam",
        r"HKLM\SOFTWARE\Valve\Steam",
    ] {
        if let Some(p) = registry(key, "InstallPath") {
            out.push(PathBuf::from(p));
        }
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = std::env::var_os(var) {
            out.push(PathBuf::from(dir).join("Steam"));
        }
    }
    out
}

#[cfg(not(windows))]
fn candidates() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    vec![
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join("Library/Application Support/Steam"),
    ]
}

/// 读一份文本 KeyValues（太大、不是 UTF-8 的当读不了）。
pub fn read_text(path: &Path) -> Result<Obj, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}：{e}", path.display()))?;
    if meta.len() > vdf::MAX_BYTES as u64 {
        return Err(format!("{} 太大了", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}：{e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} 不是 UTF-8", path.display()))?;
    vdf::parse_text(&text).map_err(|e| format!("{}：{e}", path.display()))
}

impl Steam {
    pub fn at(root: impl Into<PathBuf>, languages: &[&str]) -> Self {
        Self {
            root: root.into(),
            languages: languages.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// 所有的库：Steam 自己的目录 + `libraryfolders.vdf` 里写的（去重，不存在的跳过）。
    pub fn libraries(&self) -> Vec<PathBuf> {
        let mut out = vec![self.root.clone()];
        if let Ok(root) = read_text(&self.root.join("steamapps").join("libraryfolders.vdf")) {
            let folders = root
                .obj("libraryfolders")
                .or_else(|| root.obj("LibraryFolders"));
            for (key, value) in folders.into_iter().flat_map(|f| f.iter()) {
                // 新格式：`"0" { "path" "…" }`；旧格式：`"1" "D:\\SteamLibrary"`（还有 `TimeNextStatsReport` 这类非数字的键）
                if key.parse::<u32>().is_err() {
                    continue;
                }
                let path = match value {
                    vdf::Value::Obj(o) => o.str("path").map(str::to_string),
                    vdf::Value::Str(s) => Some(s.clone()),
                };
                if let Some(path) = path.filter(|p| !p.is_empty()) {
                    out.push(PathBuf::from(path));
                }
            }
        }
        let mut seen = Vec::new();
        out.retain(|p| {
            let key = normalize(p);
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        out.retain(|p| p.join("steamapps").is_dir());
        out
    }

    /// 装了的游戏（每个库里的 `appmanifest_*.acf`；同一个 appid 在两个库里时取先找到的）。
    pub fn installed(&self) -> Vec<Installed> {
        let mut out: Vec<Installed> = Vec::new();
        for library in self.libraries() {
            let steamapps = library.join("steamapps");
            let Ok(entries) = std::fs::read_dir(&steamapps) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"))
                })
                .collect();
            files.sort();
            for file in files {
                let Some(app) = read_manifest(&file, &library) else {
                    continue;
                };
                if NOT_GAMES.contains(&app.appid) || out.iter().any(|a| a.appid == app.appid) {
                    continue;
                }
                out.push(app);
            }
        }
        out
    }

    /// 最近登录的账号号：`loginusers.vdf` 里标了 `MostRecent` 的，没有就取 `Timestamp` 最大的；
    /// 这份文件没有时，取 `userdata` 下 `localconfig.vdf` 最新的那个。
    pub fn account(&self) -> Option<u32> {
        if let Ok(root) = read_text(&self.root.join("config").join("loginusers.vdf")) {
            let mut best: Option<(bool, u64, u32)> = None;
            for (id, user) in root.obj("users").into_iter().flat_map(|u| u.objects()) {
                let Some(account) = id
                    .parse::<u64>()
                    .ok()
                    .and_then(|id| id.checked_sub(STEAM_ID64_BASE))
                    .and_then(|a| u32::try_from(a).ok())
                    .filter(|&a| a != 0)
                else {
                    continue;
                };
                let recent = user.str("MostRecent") == Some("1");
                let stamp = user.num::<u64>("Timestamp").unwrap_or(0);
                if best.is_none_or(|(r, s, _)| (recent, stamp) > (r, s)) {
                    best = Some((recent, stamp, account));
                }
            }
            if let Some((_, _, account)) = best {
                return Some(account);
            }
        }
        let entries = std::fs::read_dir(self.root.join("userdata")).ok()?;
        entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let account = e
                    .file_name()
                    .to_str()?
                    .parse::<u32>()
                    .ok()
                    .filter(|&a| a != 0)?;
                let modified = std::fs::metadata(e.path().join("config").join("localconfig.vdf"))
                    .ok()?
                    .modified()
                    .ok()?;
                Some((modified, account))
            })
            .max()
            .map(|(_, account)| account)
    }

    /// 一个账号每个游戏的时长（读不了 = 空）。
    pub fn playtimes(&self, account: u32) -> BTreeMap<u32, Play> {
        let path = self
            .root
            .join("userdata")
            .join(account.to_string())
            .join("config")
            .join("localconfig.vdf");
        match read_text(&path) {
            Ok(root) => playtimes_from(&root),
            Err(_) => BTreeMap::new(),
        }
    }

    /// 装了的 + 玩过的，合起来。
    pub fn snapshot(&self) -> Snapshot {
        let account = self.account();
        let mut games: BTreeMap<u32, Game> = BTreeMap::new();
        for app in self.installed() {
            games.insert(
                app.appid,
                Game {
                    appid: app.appid,
                    name: Some(app.name.clone()),
                    installed: Some(app),
                    play: None,
                },
            );
        }
        if let Some(account) = account {
            for (appid, play) in self.playtimes(account) {
                if NOT_GAMES.contains(&appid) {
                    continue;
                }
                games
                    .entry(appid)
                    .or_insert_with(|| Game {
                        appid,
                        name: None,
                        installed: None,
                        play: None,
                    })
                    .play = Some(play);
            }
        }
        Snapshot { account, games }
    }

    /// 成就缓存的目录。
    pub fn stats_dir(&self) -> PathBuf {
        self.root.join("appcache").join("stats")
    }
}

/// 路径比较用：统一斜杠、去掉结尾的斜杠；Windows 上不分大小写。
fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// 读一份 `appmanifest_*.acf`（读不了、没有 appid / 名字的跳过）。
pub fn read_manifest(file: &Path, library: &Path) -> Option<Installed> {
    let root = read_text(file).ok()?;
    let app = root.obj("AppState")?;
    let appid = app.num::<u32>("appid").filter(|&id| id != 0)?;
    let name = app.str("name").map(str::trim).filter(|n| !n.is_empty())?;
    let dir = app.str("installdir").unwrap_or_default();
    let flags = app.num::<u64>("StateFlags").unwrap_or(4);
    Some(Installed {
        appid,
        name: name.to_string(),
        install_path: library.join("steamapps").join("common").join(dir),
        library: library.to_path_buf(),
        size_bytes: app.num("SizeOnDisk").unwrap_or(0),
        last_updated: app.num("LastUpdated").unwrap_or(0),
        fully_installed: flags & 4 != 0,
    })
}

/// `UserLocalConfigStore › Software › Valve › Steam › apps › <appid>` 里的 `Playtime`、`Playtime2wks`、`LastPlayed`。
/// 只要有其中一项的才算玩过。
pub fn playtimes_from(root: &Obj) -> BTreeMap<u32, Play> {
    let mut out = BTreeMap::new();
    let Some(apps) = root
        .obj("UserLocalConfigStore")
        .and_then(|r| r.path(&["Software", "Valve", "Steam", "apps"]))
    else {
        return out;
    };
    for (key, fields) in apps.objects() {
        let Some(appid) = key.parse::<u32>().ok().filter(|&id| id != 0) else {
            continue;
        };
        let minutes = fields.num::<u64>("Playtime");
        let two_weeks = fields.num::<u64>("Playtime2wks");
        let last = fields.num::<u64>("LastPlayed");
        if minutes.is_none() && last.is_none_or(|t| t == 0) {
            continue;
        }
        out.insert(
            appid,
            Play {
                minutes: minutes.unwrap_or(0),
                two_weeks_minutes: two_weeks.unwrap_or(0),
                last_played: last.unwrap_or(0),
            },
        );
    }
    out
}

/// SteamID64 → 账号号（测试和合成目录用）。
pub fn account_of(steam_id64: u64) -> Option<u32> {
    steam_id64
        .checked_sub(STEAM_ID64_BASE)
        .and_then(|a| u32::try_from(a).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_dedupe_and_order() {
        assert_eq!(languages(None), vec!["schinese", "english"]);
        assert_eq!(
            languages(Some("English".into())),
            vec!["english", "schinese"]
        );
        assert_eq!(
            languages(Some("japanese".into())),
            vec!["japanese", "schinese", "english"]
        );
    }

    #[test]
    fn playtimes_skip_entries_without_play() {
        let root = vdf::parse_text(
            r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "Apps" {
                "620" { "LastPlayed" "1700000000" "Playtime" "125" "Playtime2wks" "30" }
                "570" { "Playtime" "0" }
                "999" { "cloud" { "last_sync_state" "synchronized" } }
                "1" { "LastPlayed" "0" }
                "abc" { "Playtime" "5" }
            } } } } }"#,
        )
        .unwrap();
        let plays = playtimes_from(&root);
        assert_eq!(plays.len(), 2);
        assert_eq!(
            plays[&620],
            Play {
                minutes: 125,
                two_weeks_minutes: 30,
                last_played: 1_700_000_000
            }
        );
        assert_eq!(plays[&570].minutes, 0);
    }

    #[test]
    fn account_math() {
        assert_eq!(account_of(76561198000000001), Some(39_734_273));
        assert_eq!(account_of(5), None);
    }

    #[test]
    fn normalize_paths() {
        assert_eq!(
            normalize(Path::new(r"C:\Steam\")),
            normalize(Path::new("C:/Steam"))
        );
    }
}
