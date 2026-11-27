//! 成就：从 Steam 本机的缓存 `appcache/stats/` 里读（二进制 KeyValues），不联网、不要 Web API Key。
//!
//! - `UserGameStatsSchema_<appid>.bin`：这个游戏有哪些成就。结构 `<appid> › stats › <统计号> › bits › <位> ›
//!   name（接口名）/ display › name、desc（按语言）/ hidden`，另有 `<appid> › gamename`（游戏名）。
//! - `UserGameStats_<账号>_<appid>.bin`：这个账号解锁了哪些。结构 `cache › <统计号> › data`（位图）和
//!   `AchievementTimes › <位>`（解锁时间，Unix 秒）。
//!
//! 位置和结构照 NxLibrary（MIT，`Sources/NXLibraryCore/Steam/SteamAchievementReader.swift`）。和它不同的是：
//! 解锁 = 有解锁时间 **或** `data` 里那一位是 1（只有位、没有时间的，解锁时间当不知道）。
//! 只有这台电脑上加载过这个游戏的统计时 Steam 才写这两份缓存；没有就是“不知道”，不是“一个都没解锁”。

use std::collections::BTreeMap;
use std::path::Path;

use crate::steam::Steam;
use crate::vdf::{self, Obj};

/// 一个成就。
#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    /// 接口名（`ACH_WIN_ONE_GAME`），同一个游戏里不重复。
    pub api_name: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    pub unlocked: bool,
    /// 解锁时间（Unix 秒）；没解锁或不知道 = None。
    pub unlocked_at: Option<u64>,
}

/// 一个游戏的成就。
#[derive(Debug, Clone, PartialEq)]
pub struct GameAchievements {
    pub appid: u32,
    /// 缓存里的游戏名（没装的游戏靠它知道名字）。
    pub game_name: Option<String>,
    pub list: Vec<Achievement>,
}

impl GameAchievements {
    pub fn unlocked(&self) -> usize {
        self.list.iter().filter(|a| a.unlocked).count()
    }

    /// 解锁了的，最近的在前（不知道时间的排最后）。
    pub fn recent(&self) -> Vec<&Achievement> {
        let mut out: Vec<&Achievement> = self.list.iter().filter(|a| a.unlocked).collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.unlocked_at.unwrap_or(0)));
        out
    }
}

/// 读二进制缓存（不超过 8 MiB：这些文件一般几 KB 到几百 KB）。
fn read_binary(path: &Path) -> Result<Option<Obj>, String> {
    const MAX: u64 = 8 * 1024 * 1024;
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}：{e}", path.display())),
    };
    if meta.len() > MAX {
        return Err(format!("{} 太大了", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}：{e}", path.display()))?;
    vdf::parse_binary(&bytes)
        .map(Some)
        .map_err(|e| format!("{}：{e}", path.display()))
}

/// 从模式文件里取一种语言的字：`display › name` 可能是按语言的一层，也可能直接是字。
fn localized(display: &Obj, key: &str, languages: &[String]) -> Option<String> {
    if let Some(text) = display.str(key).filter(|s| !s.is_empty()) {
        return Some(text.to_string());
    }
    let by_lang = display.obj(key)?;
    languages
        .iter()
        .find_map(|lang| by_lang.str(lang).filter(|s| !s.is_empty()))
        .or_else(|| {
            by_lang.iter().find_map(|(k, v)| match v {
                vdf::Value::Str(s) if !s.is_empty() && k != "token" => Some(s.as_str()),
                _ => None,
            })
        })
        .map(str::to_string)
}

/// 一个成就的定义（还没对上解锁）。
struct Def {
    stat: String,
    bit: String,
    bit_index: u32,
    api_name: String,
    name: String,
    description: String,
    hidden: bool,
}

/// 模式文件 → 游戏名 + 成就的定义（按统计号、位排好）。
fn schema(root: &Obj, appid: u32, languages: &[String]) -> (Option<String>, Vec<Def>) {
    let Some(game) = root.obj(&appid.to_string()) else {
        return (None, Vec::new());
    };
    let game_name = game
        .str("gamename")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut defs = Vec::new();
    for (stat, fields) in game.obj("stats").into_iter().flat_map(|s| s.objects()) {
        if stat.parse::<u32>().is_err() {
            continue;
        }
        for (bit, b) in fields.obj("bits").into_iter().flat_map(|b| b.objects()) {
            let Ok(bit_index) = bit.parse::<u32>() else {
                continue;
            };
            let Some(api_name) = b.str("name").filter(|s| !s.is_empty()) else {
                continue;
            };
            let display = b.obj("display").cloned().unwrap_or_default();
            defs.push(Def {
                stat: stat.to_string(),
                bit: bit.to_string(),
                bit_index,
                api_name: api_name.to_string(),
                name: localized(&display, "name", languages)
                    .unwrap_or_else(|| api_name.to_string()),
                description: localized(&display, "desc", languages).unwrap_or_default(),
                hidden: display.str("hidden") == Some("1"),
            });
        }
    }
    defs.sort_by_key(|d| (d.stat.parse::<u32>().unwrap_or(0), d.bit_index));
    (game_name, defs)
}

/// 统计文件 → 每个统计号的（位图，各位的解锁时间）。
fn unlocks(root: &Obj) -> BTreeMap<String, (u32, BTreeMap<String, u64>)> {
    let mut out = BTreeMap::new();
    for (stat, fields) in root.obj("cache").into_iter().flat_map(|c| c.objects()) {
        // 位图按 32 位无符号看（存的是 int32）
        let data = fields.num::<i64>("data").map(|d| d as u32).unwrap_or(0);
        let times = fields
            .obj("AchievementTimes")
            .map(|t| {
                t.iter()
                    .filter_map(|(bit, v)| match v {
                        vdf::Value::Str(s) => Some((bit.to_string(), s.parse::<u64>().ok()?)),
                        vdf::Value::Obj(_) => None,
                    })
                    .filter(|(_, t)| *t > 0)
                    .collect()
            })
            .unwrap_or_default();
        out.insert(stat.to_string(), (data, times));
    }
    out
}

/// 只读模式文件里的游戏名（没装的游戏用它补名字）。
pub fn game_name(steam: &Steam, appid: u32) -> Option<String> {
    let path = steam
        .stats_dir()
        .join(format!("UserGameStatsSchema_{appid}.bin"));
    let root = read_binary(&path).ok()??;
    schema(&root, appid, &steam.languages).0
}

/// 一个游戏的成就。模式文件或这个账号的统计文件没有 = `Ok(None)`（不知道）；有但读不了 = `Err`。
/// 模式里一个成就都没有（这个游戏没有成就）= `Ok(Some)`，列表是空的。
pub fn read(steam: &Steam, account: u32, appid: u32) -> Result<Option<GameAchievements>, String> {
    let dir = steam.stats_dir();
    let Some(schema_root) = read_binary(&dir.join(format!("UserGameStatsSchema_{appid}.bin")))?
    else {
        return Ok(None);
    };
    let Some(stats_root) = read_binary(&dir.join(format!("UserGameStats_{account}_{appid}.bin")))?
    else {
        return Ok(None);
    };
    let (game_name, defs) = schema(&schema_root, appid, &steam.languages);
    let unlocks = unlocks(&stats_root);
    let list = defs
        .into_iter()
        .map(|d| {
            let (data, times) = unlocks
                .get(&d.stat)
                .map(|(data, times)| (*data, Some(times)))
                .unwrap_or((0, None));
            let time = times.and_then(|t| t.get(&d.bit)).copied();
            let by_bit = d.bit_index < 32 && data & (1 << d.bit_index) != 0;
            Achievement {
                api_name: d.api_name,
                name: d.name,
                description: d.description,
                hidden: d.hidden,
                unlocked: time.is_some() || by_bit,
                unlocked_at: time,
            }
        })
        .collect();
    Ok(Some(GameAchievements {
        appid,
        game_name,
        list,
    }))
}

/// 这个账号有统计缓存的游戏，最近改过的在前（成就解锁时 Steam 会改这份文件），最多 `limit` 个。
pub fn recent_games(steam: &Steam, account: u32, limit: usize) -> Vec<u32> {
    let prefix = format!("UserGameStats_{account}_");
    let Ok(entries) = std::fs::read_dir(steam.stats_dir()) else {
        return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, u32)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let appid = name
                .strip_prefix(&prefix)?
                .strip_suffix(".bin")?
                .parse::<u32>()
                .ok()?;
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((modified, appid))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().take(limit).map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vdf::write::{self, obj, str as s};

    fn langs() -> Vec<String> {
        vec!["schinese".into(), "english".into()]
    }

    fn schema_bytes() -> Vec<u8> {
        write::file(&write::top([(
            "620",
            obj([
                ("gamename", s("Portal 2")),
                ("version", write::int(3)),
                (
                    "stats",
                    obj([
                        (
                            "1",
                            obj([
                                ("type", s("4")),
                                (
                                    "bits",
                                    obj([
                                        (
                                            "0",
                                            obj([
                                                ("name", s("ACH_A")),
                                                ("bit", write::int(0)),
                                                (
                                                    "display",
                                                    obj([
                                                        (
                                                            "name",
                                                            obj([
                                                                ("english", s("First")),
                                                                ("schinese", s("第一个")),
                                                                (
                                                                    "token",
                                                                    s("NEW_ACHIEVEMENT_1_0_NAME"),
                                                                ),
                                                            ]),
                                                        ),
                                                        ("desc", obj([("english", s("Do it"))])),
                                                        ("hidden", s("0")),
                                                    ]),
                                                ),
                                            ]),
                                        ),
                                        (
                                            "1",
                                            obj([
                                                ("name", s("ACH_B")),
                                                (
                                                    "display",
                                                    obj([("name", s("Plain")), ("hidden", s("1"))]),
                                                ),
                                            ]),
                                        ),
                                        ("2", obj([("name", s("ACH_C"))])),
                                    ]),
                                ),
                            ]),
                        ),
                        ("2", obj([("type", s("1")), ("name", s("kills"))])),
                    ]),
                ),
            ]),
        )]))
    }

    #[test]
    fn schema_names_languages_and_fallbacks() {
        let root = vdf::parse_binary(&schema_bytes()).unwrap();
        let (name, defs) = schema(&root, 620, &langs());
        assert_eq!(name.as_deref(), Some("Portal 2"));
        assert_eq!(defs.len(), 3);
        assert_eq!(defs[0].name, "第一个");
        assert_eq!(defs[0].description, "Do it", "没有中文的说明退回英文");
        assert_eq!(defs[1].name, "Plain");
        assert!(defs[1].hidden);
        assert_eq!(defs[2].name, "ACH_C", "没有显示名时用接口名");
        let (_, english) = schema(&root, 620, &["english".to_string()]);
        assert_eq!(english[0].name, "First");
        let (none, empty) = schema(&root, 999, &langs());
        assert!(none.is_none() && empty.is_empty());
    }

    #[test]
    fn unlocks_by_time_or_bit() {
        let stats = write::file(&write::top([(
            "cache",
            obj([
                ("crc", write::int(123)),
                ("PendingChanges", write::int(0)),
                (
                    "1",
                    obj([
                        ("data", write::int(0b101)),
                        ("AchievementTimes", obj([("0", write::int(1_700_000_000))])),
                    ]),
                ),
            ]),
        )]));
        let root = vdf::parse_binary(&stats).unwrap();
        let u = unlocks(&root);
        assert_eq!(u["1"].0, 0b101);
        assert_eq!(u["1"].1["0"], 1_700_000_000);
        assert!(!u.contains_key("crc"));
    }

    #[test]
    fn negative_bitmap_is_bit_31() {
        let stats = write::file(&write::top([(
            "cache",
            obj([("1", obj([("data", write::int(i32::MIN))]))]),
        )]));
        let u = unlocks(&vdf::parse_binary(&stats).unwrap());
        assert_eq!(u["1"].0, 1 << 31);
    }
}
