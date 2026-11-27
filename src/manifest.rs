//! Kotone 清单（Kotone 插件标准 0.1）：资源 `kotone://manifest`，`application/json`。
//!
//! 别的宿主不认识这个资源，不读就是了；Kotone 连上以后直接 `resources/read` 它，按里面的观察项
//! 轮询只读工具、产生事件，事件只进玩家的自动化（“当……的时候”）。
//!
//! - `games` 是空的：Steam 是平台，不挂在某一个游戏上（Kotone 按 60 秒的下限一直轮询）；
//! - 两个观察项都 120 秒一次（比下限保守）：读的都是本机的小文件；
//! - 没有 `risk`：只读本机文件，不联网、不碰游戏、不违反谁的条款。

use serde_json::{json, Value};

/// 资源地址（Kotone 插件标准固定的）。
pub const URI: &str = "kotone://manifest";
pub const MIME: &str = "application/json";

pub fn manifest() -> Value {
    json!({
        "standard": "0.1",
        "games": [],
        "events": [
            {
                "name": "recently_played",
                "label": "玩了一个 Steam 游戏（最近玩的记录变了）",
                "data": {
                    "from": "上一次的最近玩时间（Unix 秒）",
                    "to": "这一次的最近玩时间（Unix 秒）",
                    "appid": "最近玩的游戏的 appid",
                    "name": "最近玩的游戏名"
                }
            },
            {
                "name": "achievement_unlocked",
                "label": "解锁了一个 Steam 成就",
                "data": {
                    "appid": "游戏的 appid",
                    "game": "游戏名",
                    "name": "成就名",
                    "description": "成就的说明",
                    "unlockedAt": "解锁时间（Unix 秒，可能为空）"
                }
            }
        ],
        "watches": [
            {
                "event": "recently_played",
                "tool": "recent",
                "arguments": { "limit": 1 },
                "everySeconds": 120,
                "compare": "changed",
                "field": "lastPlayed"
            },
            {
                "event": "achievement_unlocked",
                "tool": "achievements",
                "arguments": { "limit": 20 },
                "everySeconds": 120,
                "compare": "new",
                "list": "achievements",
                "id": "id"
            }
        ]
    })
}

/// 资源的正文（排好版的 JSON）。
pub fn text() -> String {
    serde_json::to_string_pretty(&manifest()).expect("清单能写成 JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snake(s: &str) -> bool {
        let mut chars = s.chars();
        chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }

    fn camel(s: &str) -> bool {
        s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && s.chars().all(|c| c.is_ascii_alphanumeric())
    }

    /// 照契约第 2、3 节核对：字段、类型、名字的写法、观察项指向登记过的事件和真有的只读工具、间隔不低于下限。
    #[test]
    fn follows_the_standard() {
        let m = manifest();
        let obj = m.as_object().unwrap();
        for key in obj.keys() {
            assert!(
                ["standard", "games", "events", "watches", "risk"].contains(&key.as_str()),
                "多了字段 {key}"
            );
        }
        assert_eq!(m["standard"], "0.1");
        assert!(m["games"].as_array().unwrap().is_empty());
        let events = m["events"].as_array().unwrap();
        let names: Vec<&str> = events.iter().map(|e| e["name"].as_str().unwrap()).collect();
        for e in events {
            assert!(snake(e["name"].as_str().unwrap()));
            let label = e["label"].as_str().unwrap();
            assert!(!label.is_empty() && label.chars().count() <= 64);
            for (field, desc) in e["data"].as_object().unwrap() {
                assert!(camel(field), "data 字段 {field} 不是 camelCase");
                assert!(desc.is_string());
            }
        }
        let tools = crate::tools::list();
        for w in m["watches"].as_array().unwrap() {
            assert!(names.contains(&w["event"].as_str().unwrap()));
            let tool = tools
                .iter()
                .find(|t| t["name"] == w["tool"])
                .expect("观察项的工具要存在");
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert!(w["arguments"].is_object());
            assert!(
                w["everySeconds"].as_u64().unwrap() >= 60,
                "games 为空时下限 60 秒"
            );
            match w["compare"].as_str().unwrap() {
                "changed" => assert!(w["field"].is_string()),
                "new" => assert!(w["list"].is_string() && w["id"].is_string()),
                other => panic!("compare 不认识 {other}"),
            }
        }
    }
}
