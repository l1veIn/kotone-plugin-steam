//! 四个工具：`library`、`game`、`recent`、`achievements`。都只读（`readOnlyHint: true`），都返回
//! `structuredContent`（Kotone 的观察项要用，页面也用它画）+ 一段给人看的文字。
//!
//! 结构化结果的字段名是 camelCase；时间是 Unix 秒（没有 = null），时长是分钟，大小是字节。

use std::cmp::Reverse;

use serde_json::{json, Map, Value};

use crate::achievements::{self, GameAchievements};
use crate::steam::{self, Game, Snapshot, Steam};
use crate::text;

/// 页面（MCP App）的地址。
pub const PAGE: &str = "ui://steam/library";

/// 一次调用的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub text: String,
    pub structured: Value,
}

/// 调用的结果：`Err` 是给人看的原因（MCP 里是 `isError: true` 的结果，模型看得到、能改了参数再试）。
pub type Outcome = Result<Output, String>;

fn ui_meta() -> Value {
    // `_meta.ui.resourceUri` 是现在的写法；扁平的 `ui/resourceUri` 是旧写法，有的宿主还只认它（照 ext-apps 的 registerAppTool）
    json!({"ui": {"resourceUri": PAGE}, "ui/resourceUri": PAGE})
}

fn read_only(title: &str) -> Value {
    json!({
        "title": title,
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

/// `tools/list` 的工具（协议原样的 JSON）。
pub fn list() -> Vec<Value> {
    vec![
        json!({
            "name": "library",
            "title": "Steam 库",
            "description": "这台电脑上 Steam 装了哪些游戏：名字、appid、大小、装在哪、最后更新、总时长、最近玩。可按名字筛选、按最近玩 / 时长 / 名字 / 大小排序。只读本机文件。",
            "inputSchema": {"type": "object", "properties": {
                "query": {"type": "string", "description": "按名字筛选（包含这段字，不分大小写）"},
                "sort": {"type": "string", "enum": ["recent", "playtime", "name", "size"], "description": "排序：recent 最近玩（默认）、playtime 时长、name 名字、size 大小"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 500, "description": "最多几个（默认 100）"}
            }},
            "annotations": read_only("Steam 库"),
            "_meta": ui_meta(),
        }),
        json!({
            "name": "game",
            "title": "Steam 游戏详情",
            "description": "一个 Steam 游戏的详情：装没装、大小、总时长、近两周时长、最近玩、成就进度和最近解锁的几个。用 appid 或名字找。",
            "inputSchema": {"type": "object", "properties": {
                "appid": {"type": "integer", "description": "游戏的 appid"},
                "name": {"type": "string", "description": "游戏名（不知道 appid 时用；不分大小写，可以只写一部分）"}
            }},
            "annotations": read_only("Steam 游戏详情"),
            "_meta": ui_meta(),
        }),
        json!({
            "name": "recent",
            "title": "最近玩的 Steam 游戏",
            "description": "最近玩的 Steam 游戏（按最近玩排序，含没装的）。结果顶层的 appid、name、lastPlayed 是最近玩的那一个。",
            "inputSchema": {"type": "object", "properties": {
                "limit": {"type": "integer", "minimum": 1, "maximum": 50, "description": "最多几个（默认 10）"}
            }},
            "annotations": read_only("最近玩的 Steam 游戏"),
        }),
        json!({
            "name": "achievements",
            "title": "最近解锁的 Steam 成就",
            "description": "最近解锁的 Steam 成就（最近的在前）。给 appid 只看这个游戏（另带解锁了几个、一共几个）；不给就看所有游戏。数据来自 Steam 在本机的缓存：这台电脑上没玩过的游戏没有。",
            "inputSchema": {"type": "object", "properties": {
                "appid": {"type": "integer", "description": "只看这个游戏"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "最多几个（默认 20）"}
            }},
            "annotations": read_only("最近解锁的 Steam 成就"),
        }),
    ]
}

type Handler = fn(&Steam, &Map<String, Value>, u64) -> Outcome;

fn handler(name: &str) -> Option<Handler> {
    Some(match name {
        "library" => library,
        "game" => game,
        "recent" => recent,
        "achievements" => achievements,
        _ => return None,
    })
}

/// 调一个工具（每次重新找 Steam、重新读文件：Steam 随时在改它们）。`None` = 没有这个工具。
pub fn call(name: &str, args: &Map<String, Value>, now: u64) -> Option<Outcome> {
    let f = handler(name)?;
    Some(steam::locate().and_then(|steam| f(&steam, args, now)))
}

/// 对一个给定的 Steam 调（测试用）。
pub fn call_with(
    steam: &Steam,
    name: &str,
    args: &Map<String, Value>,
    now: u64,
) -> Option<Outcome> {
    handler(name).map(|f| f(steam, args, now))
}

// ---------------------------------------------------------------- 参数

fn int_arg(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{key} 要是正整数")),
        // 有的模型把数字写成字
        Some(Value::String(s)) => s
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| format!("{key} 要是正整数")),
        Some(_) => Err(format!("{key} 要是正整数")),
    }
}

fn limit_arg(args: &Map<String, Value>, default: u64, max: u64) -> Result<usize, String> {
    let limit = int_arg(args, "limit")?.unwrap_or(default);
    if limit == 0 || limit > max {
        return Err(format!("limit 要在 1 到 {max} 之间"));
    }
    Ok(limit as usize)
}

fn appid_arg(args: &Map<String, Value>) -> Result<Option<u32>, String> {
    int_arg(args, "appid")?
        .map(|id| u32::try_from(id).map_err(|_| "appid 不对".to_string()))
        .transpose()
}

fn str_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim()).filter(|s| !s.is_empty())),
        Some(_) => Err(format!("{key} 要是字符串")),
    }
}

// ---------------------------------------------------------------- 共用

fn ts(t: u64) -> Value {
    if t == 0 {
        Value::Null
    } else {
        json!(t)
    }
}

/// 没装的游戏不知道名字：从成就缓存里补（只补要显示的那几个）。
fn fill_name(steam: &Steam, game: &mut Game) {
    if game.name.is_none() {
        game.name = achievements::game_name(steam, game.appid);
    }
}

fn need_account(snapshot: &Snapshot) -> Result<u32, String> {
    snapshot.account.ok_or_else(|| {
        "没找到在这台电脑上登录过的 Steam 账号（时长、最近玩、成就都在账号下）".to_string()
    })
}

// ---------------------------------------------------------------- library

fn library(steam: &Steam, args: &Map<String, Value>, now: u64) -> Outcome {
    let query = str_arg(args, "query")?.map(str::to_lowercase);
    let sort = str_arg(args, "sort")?.unwrap_or("recent");
    let limit = limit_arg(args, 100, 500)?;
    let snapshot = steam.snapshot();
    let mut games: Vec<&Game> = snapshot
        .games
        .values()
        .filter(|g| g.installed.is_some())
        .collect();
    let total = games.len();
    if let Some(q) = &query {
        games.retain(|g| g.label().to_lowercase().contains(q.as_str()));
    }
    let by_name = |g: &&Game| g.label().to_lowercase();
    match sort {
        "recent" => games.sort_by_key(|g| (Reverse(g.last_played()), by_name(g))),
        "playtime" => games.sort_by_key(|g| (Reverse(g.minutes()), by_name(g))),
        "name" => games.sort_by_key(by_name),
        "size" => games.sort_by_key(|g| {
            (
                Reverse(g.installed.as_ref().map_or(0, |i| i.size_bytes)),
                by_name(g),
            )
        }),
        other => {
            return Err(format!(
                "sort 不认识 {other}（可选 recent、playtime、name、size）"
            ))
        }
    }
    let matched = games.len();
    games.truncate(limit);
    let items: Vec<Value> = games
        .iter()
        .map(|g| {
            let i = g.installed.as_ref().expect("只留了装了的");
            json!({
                "appid": g.appid,
                "name": g.label(),
                "fullyInstalled": i.fully_installed,
                "sizeBytes": i.size_bytes,
                "installPath": i.install_path.to_string_lossy(),
                "lastUpdated": ts(i.last_updated),
                "playtimeMinutes": g.minutes(),
                "lastPlayed": ts(g.last_played()),
            })
        })
        .collect();
    let sort_label = match sort {
        "recent" => "按最近玩",
        "playtime" => "按时长",
        "name" => "按名字",
        _ => "按大小",
    };
    let mut text = match &query {
        Some(q) => {
            format!("Steam 装了 {total} 个游戏，名字里有“{q}”的 {matched} 个（{sort_label}）：")
        }
        None => format!("Steam 装了 {total} 个游戏（{sort_label}）："),
    };
    for (n, g) in games.iter().enumerate() {
        let i = g.installed.as_ref().expect("只留了装了的");
        text.push_str(&format!(
            "\n{}. {}（{}）· {} · {} · {}{}",
            n + 1,
            g.label(),
            g.appid,
            text::minutes(g.minutes()),
            text::ago(g.last_played(), now),
            text::size(i.size_bytes),
            if i.fully_installed {
                ""
            } else {
                " · 在下载或更新"
            },
        ));
    }
    if matched > games.len() {
        text.push_str(&format!("\n……还有 {} 个没列出来", matched - games.len()));
    }
    if snapshot.account.is_none() {
        text.push_str("\n（没找到登录过的账号，时长和最近玩不知道）");
    }
    Ok(Output {
        text,
        structured: json!({
            "total": total,
            "matched": matched,
            "sort": sort,
            "games": items,
        }),
    })
}

// ---------------------------------------------------------------- game

fn find<'a>(
    snapshot: &'a Snapshot,
    steam: &Steam,
    args: &Map<String, Value>,
) -> Result<Game, String> {
    if let Some(appid) = appid_arg(args)? {
        let mut game = snapshot.games.get(&appid).cloned().unwrap_or(Game {
            appid,
            name: None,
            installed: None,
            play: None,
        });
        fill_name(steam, &mut game);
        if game.installed.is_none() && game.play.is_none() && game.name.is_none() {
            return Err(format!(
                "这台电脑上的 Steam 里没有 appid {appid}（没装、也没玩过）"
            ));
        }
        return Ok(game);
    }
    let Some(name) = str_arg(args, "name")? else {
        return Err("要给 appid 或 name".to_string());
    };
    let q = name.to_lowercase();
    let named = |g: &&'a Game| g.name.as_ref().map(|n| n.to_lowercase());
    let exact: Vec<&Game> = snapshot
        .games
        .values()
        .filter(|g| named(g).as_deref() == Some(q.as_str()))
        .collect();
    let mut candidates = if exact.is_empty() {
        snapshot
            .games
            .values()
            .filter(|g| named(g).is_some_and(|n| n.contains(&q)))
            .collect()
    } else {
        exact
    };
    candidates.sort_by_key(|g| Reverse(g.last_played()));
    match candidates.as_slice() {
        [] => Err(format!(
            "没找到名字里有“{name}”的游戏（没装的游戏可能不知道名字，可以用 appid）"
        )),
        [one] => Ok((*one).clone()),
        many => {
            let list: Vec<String> = many
                .iter()
                .take(10)
                .map(|g| format!("{}（{}）", g.label(), g.appid))
                .collect();
            Err(format!(
                "名字里有“{name}”的有 {} 个，用 appid 说是哪一个：{}",
                many.len(),
                list.join("、")
            ))
        }
    }
}

fn achievement_json(a: &achievements::Achievement, appid: u32, game: &str) -> Value {
    json!({
        "id": format!("{appid}:{}", a.api_name),
        "appid": appid,
        "game": game,
        "apiName": a.api_name,
        "name": a.name,
        "description": a.description,
        "unlockedAt": a.unlocked_at,
    })
}

fn game(steam: &Steam, args: &Map<String, Value>, now: u64) -> Outcome {
    let snapshot = steam.snapshot();
    let game = find(&snapshot, steam, args)?;
    let label = game.label();
    let play = game.play.unwrap_or_default();
    let achievements = match snapshot.account {
        Some(account) => achievements::read(steam, account, game.appid).unwrap_or(None),
        None => None,
    };
    let ach_json = achievements.as_ref().map(|a: &GameAchievements| {
        json!({
            "unlocked": a.unlocked(),
            "total": a.list.len(),
            "recent": a.recent().iter().take(5).map(|x| achievement_json(x, game.appid, &label)).collect::<Vec<_>>(),
        })
    });
    let installed = game.installed.as_ref();
    let mut text = format!("{label}（appid {}）", game.appid);
    match installed {
        Some(i) => text.push_str(&format!(
            "\n装了：{}，{}{}，最后更新 {}",
            i.install_path.display(),
            text::size(i.size_bytes),
            if i.fully_installed {
                ""
            } else {
                "（在下载或更新）"
            },
            text::ago(i.last_updated, now),
        )),
        None => text.push_str("\n没装"),
    }
    if snapshot.account.is_some() {
        text.push_str(&format!(
            "\n总时长 {}，近两周 {}，最近玩：{}",
            text::minutes(play.minutes),
            text::minutes(play.two_weeks_minutes),
            text::ago(play.last_played, now),
        ));
    }
    match &achievements {
        Some(a) if a.list.is_empty() => text.push_str("\n这个游戏没有成就"),
        Some(a) => {
            text.push_str(&format!("\n成就：{} / {}", a.unlocked(), a.list.len()));
            for x in a.recent().iter().take(5) {
                text.push_str(&format!(
                    "\n- {}（{}）",
                    x.name,
                    x.unlocked_at
                        .map_or("时间不知道".to_string(), |t| text::ago(t, now))
                ));
            }
        }
        None => text.push_str("\n成就：本机没有这个游戏的成就缓存"),
    }
    Ok(Output {
        text,
        structured: json!({
            "appid": game.appid,
            "name": label,
            "installed": installed.is_some(),
            "fullyInstalled": installed.map(|i| i.fully_installed),
            "installPath": installed.map(|i| i.install_path.to_string_lossy().into_owned()),
            "sizeBytes": installed.map(|i| i.size_bytes),
            "lastUpdated": installed.map_or(Value::Null, |i| ts(i.last_updated)),
            "playtimeMinutes": play.minutes,
            "playtime2WeeksMinutes": play.two_weeks_minutes,
            "lastPlayed": ts(play.last_played),
            "achievements": ach_json,
        }),
    })
}

// ---------------------------------------------------------------- recent

fn recent(steam: &Steam, args: &Map<String, Value>, now: u64) -> Outcome {
    let limit = limit_arg(args, 10, 50)?;
    let snapshot = steam.snapshot();
    need_account(&snapshot)?;
    let mut games: Vec<Game> = snapshot
        .games
        .values()
        .filter(|g| g.last_played() > 0)
        .cloned()
        .collect();
    games.sort_by_key(|g| (Reverse(g.last_played()), g.appid));
    games.truncate(limit);
    for g in &mut games {
        fill_name(steam, g);
    }
    let items: Vec<Value> = games
        .iter()
        .map(|g| {
            let play = g.play.unwrap_or_default();
            json!({
                "appid": g.appid,
                "name": g.label(),
                "installed": g.installed.is_some(),
                "lastPlayed": ts(play.last_played),
                "playtimeMinutes": play.minutes,
                "playtime2WeeksMinutes": play.two_weeks_minutes,
            })
        })
        .collect();
    let first = games.first();
    let mut text = match first {
        Some(_) => "最近玩的 Steam 游戏：".to_string(),
        None => "这个账号还没玩过 Steam 游戏".to_string(),
    };
    for (n, g) in games.iter().enumerate() {
        let play = g.play.unwrap_or_default();
        text.push_str(&format!(
            "\n{}. {}（{}）· {} · 近两周 {} · 总共 {}{}",
            n + 1,
            g.label(),
            g.appid,
            text::ago(play.last_played, now),
            text::minutes(play.two_weeks_minutes),
            text::minutes(play.minutes),
            if g.installed.is_some() {
                ""
            } else {
                " · 没装"
            },
        ));
    }
    Ok(Output {
        text,
        structured: json!({
            "appid": first.map(|g| g.appid),
            "name": first.map(|g| g.label()),
            "lastPlayed": first.map_or(Value::Null, |g| ts(g.last_played())),
            "games": items,
        }),
    })
}

// ---------------------------------------------------------------- achievements

/// 不给 appid 时看几个游戏（统计缓存最近改过的）。
const RECENT_GAMES: usize = 30;

fn achievements(steam: &Steam, args: &Map<String, Value>, now: u64) -> Outcome {
    let limit = limit_arg(args, 20, 100)?;
    let appid = appid_arg(args)?;
    let snapshot = steam.snapshot();
    let account = need_account(&snapshot)?;
    let label_of = |id: u32, from_cache: &Option<String>| {
        snapshot
            .games
            .get(&id)
            .and_then(|g| g.name.clone())
            .or_else(|| from_cache.clone())
            .unwrap_or_else(|| format!("appid {id}"))
    };
    if let Some(appid) = appid {
        let Some(game) = achievements::read(steam, account, appid)? else {
            return Err(format!(
                "本机没有 appid {appid} 的成就缓存（这台电脑上没玩过它，或者它没有成就）"
            ));
        };
        let label = label_of(appid, &game.game_name);
        let recent = game.recent();
        let items: Vec<Value> = recent
            .iter()
            .take(limit)
            .map(|a| achievement_json(a, appid, &label))
            .collect();
        let mut text = format!("{label} 的成就：{} / {}", game.unlocked(), game.list.len());
        for a in recent.iter().take(limit) {
            text.push_str(&format!(
                "\n- {}：{}（{}）",
                a.name,
                a.description,
                a.unlocked_at
                    .map_or("时间不知道".to_string(), |t| text::ago(t, now))
            ));
        }
        return Ok(Output {
            text,
            structured: json!({
                "appid": appid,
                "game": label,
                "unlocked": game.unlocked(),
                "total": game.list.len(),
                "achievements": items,
            }),
        });
    }
    let mut all: Vec<(u64, Value, String)> = Vec::new();
    for id in achievements::recent_games(steam, account, RECENT_GAMES) {
        let Ok(Some(game)) = achievements::read(steam, account, id) else {
            continue;
        };
        let label = label_of(id, &game.game_name);
        for a in game.recent() {
            let line = format!(
                "{} · {}（{}）",
                label,
                a.name,
                a.unlocked_at
                    .map_or("时间不知道".to_string(), |t| text::ago(t, now))
            );
            all.push((
                a.unlocked_at.unwrap_or(0),
                achievement_json(a, id, &label),
                line,
            ));
        }
    }
    all.sort_by_key(|(t, v, _)| {
        (
            Reverse(*t),
            v["id"].as_str().unwrap_or_default().to_string(),
        )
    });
    all.truncate(limit);
    let mut text = if all.is_empty() {
        "本机的缓存里没有解锁过的成就".to_string()
    } else {
        "最近解锁的 Steam 成就：".to_string()
    };
    for (_, _, line) in &all {
        text.push_str(&format!("\n- {line}"));
    }
    Ok(Output {
        text,
        structured: json!({
            "achievements": all.into_iter().map(|(_, v, _)| v).collect::<Vec<_>>(),
        }),
    })
}
