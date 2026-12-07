//! 在合成的假 Steam 目录上跑：找库、合账号、四个工具的结果（进程内，不起 exe）。

mod common;

use common::{fake_steam, temp, ACCOUNT_A, NOW};
use kotone_plugin_steam::steam::Steam;
use kotone_plugin_steam::tools::{call_with, Output};
use serde_json::{json, Map, Value};

fn steam(name: &str) -> Steam {
    Steam::at(fake_steam(&temp(name)), &["schinese", "english"])
}

fn call(steam: &Steam, tool: &str, args: Value) -> Result<Output, String> {
    let args: Map<String, Value> = serde_json::from_value(args).unwrap();
    call_with(steam, tool, &args, NOW).expect("有这个工具")
}

fn appids(v: &Value) -> Vec<u64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|g| g["appid"].as_u64().unwrap())
        .collect()
}

#[test]
fn libraries_accounts_and_installed() {
    let s = steam("libraries");
    let libs = s.libraries();
    assert_eq!(
        libs.len(),
        2,
        "Steam 自己 + 第二块盘；拔掉的盘跳过：{libs:?}"
    );
    assert_eq!(
        s.account(),
        Some(ACCOUNT_A),
        "标了 MostRecent 的优先于 Timestamp 大的"
    );
    let installed: Vec<u32> = s.installed().iter().map(|a| a.appid).collect();
    assert_eq!(
        installed,
        vec![1145360, 620, 413150],
        "运行库不算、坏掉的清单跳过"
    );
    let hades = s
        .installed()
        .into_iter()
        .find(|a| a.appid == 1145360)
        .unwrap();
    assert!(!hades.fully_installed);
    assert!(hades.install_path.ends_with("steamapps/common/Hades"));
}

#[test]
fn old_libraryfolders_format() {
    let dir = temp("old-format");
    let root = fake_steam(&dir);
    let lib2 = dir.join("library2").to_string_lossy().replace('\\', "\\\\");
    std::fs::write(
        root.join("steamapps/libraryfolders.vdf"),
        format!("\"LibraryFolders\"\n{{\n\t\"TimeNextStatsReport\"\t\"1\"\n\t\"ContentStatsID\"\t\"2\"\n\t\"1\"\t\"{lib2}\"\n}}\n"),
    )
    .unwrap();
    let s = Steam::at(root, &["english"]);
    assert_eq!(s.libraries().len(), 2);
    assert!(s.installed().iter().any(|a| a.appid == 413150));
}

#[test]
fn account_falls_back_to_newest_localconfig() {
    let root = fake_steam(&temp("no-loginusers"));
    std::fs::remove_file(root.join("config/loginusers.vdf")).unwrap();
    // 乙的 localconfig 改得更晚
    let b = root.join("userdata/39734274/config/localconfig.vdf");
    let text = std::fs::read_to_string(&b).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(&b, text).unwrap();
    assert_eq!(Steam::at(root, &["english"]).account(), Some(39_734_274));
}

#[test]
fn library_sorts_and_filters() {
    let s = steam("library");
    let out = call(&s, "steam.library", json!({})).unwrap();
    let sc = &out.structured;
    assert_eq!(sc["total"], 3);
    assert_eq!(sc["sort"], "recent");
    assert_eq!(appids(&sc["games"]), vec![1145360, 620, 413150]);
    let portal = &sc["games"][1];
    assert_eq!(portal["name"], "Portal 2");
    assert_eq!(portal["playtimeMinutes"], 1234);
    assert_eq!(portal["lastPlayed"], 1_799_900_000u64);
    assert_eq!(portal["sizeBytes"], 13_207_024_435u64);
    assert_eq!(portal["fullyInstalled"], true);
    assert_eq!(
        sc["games"][2]["lastPlayed"],
        Value::Null,
        "星露谷有时长、没有最近玩"
    );
    assert!(
        out.text
            .contains("Portal 2（620）· 20.6 小时 · 昨天 · 12.3 GB"),
        "{}",
        out.text
    );
    assert!(out.text.contains("在下载或更新"));

    let by_time = call(&s, "steam.library", json!({"sort": "playtime"})).unwrap();
    assert_eq!(
        appids(&by_time.structured["games"]),
        vec![1145360, 620, 413150]
    );
    let by_name = call(&s, "steam.library", json!({"sort": "name"})).unwrap();
    assert_eq!(
        appids(&by_name.structured["games"]),
        vec![1145360, 620, 413150]
    );
    let by_size = call(&s, "steam.library", json!({"sort": "size"})).unwrap();
    assert_eq!(
        appids(&by_size.structured["games"]),
        vec![1145360, 620, 413150]
    );

    let q = call(&s, "steam.library", json!({"query": "PORTAL"})).unwrap();
    assert_eq!(appids(&q.structured["games"]), vec![620]);
    assert_eq!(q.structured["matched"], 1);
    let limited = call(&s, "steam.library", json!({"limit": "2"})).unwrap();
    assert_eq!(limited.structured["games"].as_array().unwrap().len(), 2);
    assert!(limited.text.contains("还有 1 个"));

    assert!(call(&s, "steam.library", json!({"sort": "random"})).is_err());
    assert!(call(&s, "steam.library", json!({"limit": 0})).is_err());
    assert!(call(&s, "steam.library", json!({"limit": -1})).is_err());
    assert!(call(&s, "steam.library", json!({"query": 5})).is_err());
}

#[test]
fn game_details_and_lookup() {
    let s = steam("game");
    let out = call(&s, "steam.game", json!({"appid": 620})).unwrap();
    let sc = &out.structured;
    assert_eq!(sc["name"], "Portal 2");
    assert_eq!(sc["installed"], true);
    assert_eq!(sc["playtime2WeeksMinutes"], 95);
    assert_eq!(sc["achievements"]["unlocked"], 2, "有时间的和只有位的都算");
    assert_eq!(sc["achievements"]["total"], 3);
    let recent = sc["achievements"]["recent"].as_array().unwrap();
    assert_eq!(recent[0]["name"], "醒来");
    assert_eq!(recent[0]["unlockedAt"], 1_799_000_000u64);
    assert_eq!(recent[1]["name"], "激光");
    assert_eq!(recent[1]["unlockedAt"], Value::Null);
    assert_eq!(recent[0]["id"], "620:ACH_WAKE_UP");
    assert!(out.text.contains("成就：2 / 3"), "{}", out.text);

    // 没装、玩过的：名字从成就缓存里补
    let dota = call(&s, "steam.game", json!({"appid": "570"})).unwrap();
    assert_eq!(dota.structured["name"], "Dota 2");
    assert_eq!(dota.structured["installed"], false);
    assert_eq!(dota.structured["sizeBytes"], Value::Null);
    assert_eq!(dota.structured["achievements"]["unlocked"], 0);

    // 有模式没有统计 = 不知道
    let stardew = call(&s, "steam.game", json!({"name": "stardew"})).unwrap();
    assert_eq!(stardew.structured["appid"], 413150);
    assert_eq!(stardew.structured["achievements"], Value::Null);

    assert_eq!(
        call(&s, "steam.game", json!({"name": "hades"}))
            .unwrap()
            .structured["appid"],
        1145360
    );
    let none = call(&s, "steam.game", json!({"name": "不存在的游戏"})).unwrap_err();
    assert!(none.contains("没找到"));
    let ambiguous = call(&s, "steam.game", json!({"name": "a"})).unwrap_err();
    assert!(ambiguous.contains("用 appid"), "{ambiguous}");
    assert!(call(&s, "steam.game", json!({"appid": 1})).is_err());
    assert!(call(&s, "steam.game", json!({})).is_err());
}

#[test]
fn recent_puts_the_latest_on_top() {
    let s = steam("recent");
    let out = call(&s, "steam.recent", json!({})).unwrap();
    let sc = &out.structured;
    assert_eq!(sc["appid"], 1145360);
    assert_eq!(sc["name"], "Hades");
    assert_eq!(sc["lastPlayed"], 1_799_990_000u64);
    assert_eq!(
        appids(&sc["games"]),
        vec![1145360, 620, 570],
        "运行库、没有最近玩的不算"
    );
    assert_eq!(sc["games"][2]["name"], "Dota 2");
    assert_eq!(sc["games"][2]["installed"], false);
    let one = call(&s, "steam.recent", json!({"limit": 1})).unwrap();
    assert_eq!(one.structured["games"].as_array().unwrap().len(), 1);
}

#[test]
fn achievements_across_games_and_one_game() {
    let s = steam("achievements");
    let out = call(&s, "steam.achievements", json!({})).unwrap();
    let list = out.structured["achievements"].as_array().unwrap();
    let ids: Vec<&str> = list.iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        vec!["1145360:ACH_FISH", "620:ACH_WAKE_UP", "620:ACH_LASER"]
    );
    assert_eq!(list[0]["game"], "Hades");
    assert_eq!(list[0]["name"], "钓鱼");
    assert_eq!(list[0]["description"], "Catch a fish");
    assert_eq!(list[0]["unlockedAt"], 1_799_995_000u64);

    let one = call(&s, "steam.achievements", json!({"appid": 620, "limit": 1})).unwrap();
    assert_eq!(one.structured["unlocked"], 2);
    assert_eq!(one.structured["total"], 3);
    assert_eq!(one.structured["achievements"].as_array().unwrap().len(), 1);
    assert!(call(&s, "steam.achievements", json!({"appid": 413150})).is_err());

    // 英文
    let en = Steam::at(s.root.clone(), &["english"]);
    let out = call(&en, "steam.achievements", json!({"appid": 620})).unwrap();
    assert_eq!(out.structured["achievements"][0]["name"], "Wake Up Call");
}

#[test]
fn broken_and_missing_files_do_not_guess() {
    let root = fake_steam(&temp("broken"));
    // 成就缓存写到一半
    let stats = root.join(format!("appcache/stats/UserGameStats_{ACCOUNT_A}_620.bin"));
    let bytes = std::fs::read(&stats).unwrap();
    std::fs::write(&stats, &bytes[..bytes.len() - 1]).unwrap();
    let s = Steam::at(root.clone(), &["english"]);
    assert_eq!(
        call(&s, "steam.game", json!({"appid": 620}))
            .unwrap()
            .structured["achievements"],
        Value::Null
    );
    assert!(call(&s, "steam.achievements", json!({"appid": 620}))
        .unwrap_err()
        .contains("格式不对"));
    // 没有账号：库照样有，时长、成就没有
    std::fs::remove_file(root.join("config/loginusers.vdf")).unwrap();
    std::fs::remove_dir_all(root.join("userdata")).unwrap();
    let lib = call(&s, "steam.library", json!({})).unwrap();
    assert_eq!(lib.structured["total"], 3);
    assert!(lib.text.contains("没找到登录过的账号"));
    assert!(call(&s, "steam.recent", json!({}))
        .unwrap_err()
        .contains("账号"));
}
