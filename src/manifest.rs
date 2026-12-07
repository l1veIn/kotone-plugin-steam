//! Kotone 清单（Kotone 插件标准 0.2）：资源 `kotone://manifest`，`application/json`。
//!
//! 唯一来源是根目录的 `plugin.toml`；`kotone://manifest` 把它原样转成 JSON 交给宿主。

use serde_json::Value;

/// 资源地址（Kotone 插件标准固定的）。
pub const URI: &str = "kotone://manifest";
pub const MIME: &str = "application/json";

/// `plugin.toml` 原文。
pub const TOML: &str = include_str!("../plugin.toml");

pub fn manifest() -> Value {
    let table: toml::Value = toml::from_str(TOML).expect("plugin.toml 应当是合法 TOML");
    serde_json::to_value(&table).expect("plugin.toml 应当能转成 JSON")
}

/// 资源的正文（排好版的 JSON）。
pub fn text() -> String {
    serde_json::to_string_pretty(&manifest()).expect("清单能写成 JSON")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_name(id: &str, s: &str) -> bool {
        let Some((prefix, rest)) = s.split_once('.') else {
            return false;
        };
        prefix == id
            && !rest.is_empty()
            && rest.split('.').all(|seg| {
                let mut chars = seg.chars();
                chars.next().is_some_and(|c| c.is_ascii_lowercase())
                    && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            })
    }

    fn camel(s: &str) -> bool {
        s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && s.chars().all(|c| c.is_ascii_alphanumeric())
    }

    /// 照 Kotone 插件标准 0.2 核对：必填 6 项、工具与事件全名、观察项指向登记过的事件和只读工具。
    #[test]
    fn follows_the_standard() {
        let m = manifest();
        assert_eq!(m["manifest_version"], 2);
        assert_eq!(m["kotone"], ">=0.2");
        assert_eq!(m["bridge_api"], 1);
        assert_eq!(m["id"], "steam");
        assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(m["activation"], "always");

        let id = m["id"].as_str().unwrap();
        let events = m["events"].as_array().unwrap();
        let event_names: Vec<&str> = events.iter().map(|e| e["name"].as_str().unwrap()).collect();
        for e in events {
            let name = e["name"].as_str().unwrap();
            assert!(full_name(id, name), "事件名不合规：{name}");
            let label = e["label"].as_str().unwrap();
            assert!(!label.is_empty() && label.chars().count() <= 64);
            let props = e["schema"]["properties"].as_object().unwrap();
            for (field, spec) in props {
                assert!(camel(field), "schema 字段 {field} 不是 camelCase");
                assert!(spec["description"].is_string());
            }
        }

        let tools = crate::tools::list();
        for w in m["watches"].as_array().unwrap() {
            assert!(event_names.contains(&w["event"].as_str().unwrap()));
            let tool = tools
                .iter()
                .find(|t| t["name"] == w["tool"])
                .expect("观察项的工具要存在");
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert!(w["arguments"].is_object());
            assert!(w["every_seconds"].as_u64().unwrap() >= 60);
            match w["compare"].as_str().unwrap() {
                "changed" => assert!(w["field"].is_string()),
                "new" => assert!(w["list"].is_string() && w["id"].is_string()),
                other => panic!("compare 不认识 {other}"),
            }
        }
    }
}
