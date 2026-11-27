//! 合成一个假的 Steam 目录（全部是编出来的数据，不读任何人真实的 Steam）。
//!
//! 文本文件在 `tests/fixtures/`（`$STEAM`、`$LIB2`、`$GONE` 换成临时目录里的真路径，反斜杠照 Steam 的写法转义）；
//! 成就的二进制缓存在这里用 `vdf::write` 现写。账号：甲 = 39734273（`MostRecent`），乙 = 39734274。

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use kotone_plugin_steam::vdf::write::{self, int, obj, str as s, Bin};

pub const ACCOUNT_A: u32 = 39_734_273;
pub const ACCOUNT_B: u32 = 39_734_274;
/// 测试里的“现在”（Unix 秒）：比夹具里最近的时间晚一点。
pub const NOW: u64 = 1_800_000_000;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn escape(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "\\\\")
}

fn copy_tree(from: &Path, to: &Path, replace: &dyn Fn(String) -> String) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target, replace);
        } else {
            let text = std::fs::read_to_string(entry.path()).unwrap();
            std::fs::write(target, replace(text)).unwrap();
        }
    }
}

/// 一个成就：位号、接口名、中文名、英文名。
fn bit(name: &str, zh: &str, en: &str, desc: &str) -> Bin {
    obj([
        ("name", s(name)),
        (
            "display",
            obj([
                ("name", obj([("english", s(en)), ("schinese", s(zh))])),
                ("desc", obj([("english", s(desc))])),
                ("hidden", s("0")),
            ]),
        ),
    ])
}

fn schema(appid: u32, game: &str, bits: Vec<(String, Bin)>) -> Vec<u8> {
    write::file(&[(
        appid.to_string(),
        obj([
            ("gamename", s(game)),
            (
                "stats",
                obj([("1", obj([("type", s("4")), ("bits", Bin::Obj(bits))]))]),
            ),
        ]),
    )])
}

fn stats(data: i32, times: Vec<(String, Bin)>) -> Vec<u8> {
    write::file(&write::top([(
        "cache",
        obj([
            ("crc", int(1)),
            (
                "1",
                obj([("data", int(data)), ("AchievementTimes", Bin::Obj(times))]),
            ),
        ]),
    )]))
}

fn n(i: u32) -> String {
    i.to_string()
}

/// 在 `dir` 下合成：`dir/steam`（Steam 本身）、`dir/library2`（第二个库）。返回 Steam 的目录。
pub fn fake_steam(dir: &Path) -> PathBuf {
    let _ = std::fs::remove_dir_all(dir);
    let steam = dir.join("steam");
    let lib2 = dir.join("library2");
    let gone = dir.join("gone");
    let (s1, s2, s3) = (escape(&steam), escape(&lib2), escape(&gone));
    let replace = move |t: String| {
        t.replace("$STEAM", &s1)
            .replace("$LIB2", &s2)
            .replace("$GONE", &s3)
    };
    copy_tree(&fixtures().join("steam"), &steam, &replace);
    copy_tree(&fixtures().join("library2"), &lib2, &replace);

    let stats_dir = steam.join("appcache").join("stats");
    std::fs::create_dir_all(&stats_dir).unwrap();
    let put = |name: String, bytes: Vec<u8>| std::fs::write(stats_dir.join(name), bytes).unwrap();

    // Portal 2：3 个成就，甲解锁了 0（有时间）和 2（只有位、没有时间）
    put(
        "UserGameStatsSchema_620.bin".into(),
        schema(
            620,
            "Portal 2",
            vec![
                (
                    n(0),
                    bit(
                        "ACH_WAKE_UP",
                        "醒来",
                        "Wake Up Call",
                        "Survive the manual override",
                    ),
                ),
                (
                    n(1),
                    bit(
                        "ACH_YOU_MONSTER",
                        "你这个怪物",
                        "You Monster",
                        "Reunite with GLaDOS",
                    ),
                ),
                (
                    n(2),
                    bit(
                        "ACH_LASER",
                        "激光",
                        "Undiscouraged",
                        "Complete the first Thermal Discouragement Beam test",
                    ),
                ),
            ],
        ),
    );
    put(
        format!("UserGameStats_{ACCOUNT_A}_620.bin"),
        stats(0b101, vec![(n(0), int(1_799_000_000))]),
    );
    // 乙在 Portal 2 里全解锁了（不该被用到）
    put(
        format!("UserGameStats_{ACCOUNT_B}_620.bin"),
        stats(
            0b111,
            vec![(n(0), int(1_799_000_001)), (n(1), int(1_799_000_002))],
        ),
    );
    // Hades：2 个成就，甲解锁了 1 个（更晚）
    put(
        "UserGameStatsSchema_1145360.bin".into(),
        schema(
            1_145_360,
            "Hades",
            vec![
                (
                    n(0),
                    bit(
                        "ACH_ESCAPE",
                        "逃出去",
                        "Is There No Escape?",
                        "Escape the Underworld",
                    ),
                ),
                (n(1), bit("ACH_FISH", "钓鱼", "Fishing", "Catch a fish")),
            ],
        ),
    );
    put(
        format!("UserGameStats_{ACCOUNT_A}_1145360.bin"),
        stats(0b10, vec![(n(1), int(1_799_995_000))]),
    );
    // Dota 2：没装、玩过；名字只在成就的模式文件里
    put(
        "UserGameStatsSchema_570.bin".into(),
        schema(
            570,
            "Dota 2",
            vec![(n(0), bit("ACH_WIN", "赢一局", "Win", "Win a match"))],
        ),
    );
    put(
        format!("UserGameStats_{ACCOUNT_A}_570.bin"),
        stats(0, vec![]),
    );
    // Stardew Valley：只有模式文件，没有甲的统计 → 不知道
    put(
        "UserGameStatsSchema_413150.bin".into(),
        schema(
            413_150,
            "Stardew Valley",
            vec![(n(0), bit("ACH_FARM", "农场", "Farm", "Farm"))],
        ),
    );
    steam
}

/// 每个测试自己的临时目录（cargo 给集成测试的 `target/tmp` 下面）。
pub fn temp(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("steam-tests")
        .join(name)
}
