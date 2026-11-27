//! 起真的 exe（stdio），用 rmcp 的客户端说 MCP：握手（两个协议版本）、`tools/list`、调每个工具、
//! 读 `kotone://manifest`（照 Kotone 插件标准 0.1 核对）和 `ui://steam/library`。Steam 是合成的假目录（`STEAM_DIR`）。

mod common;

use std::process::Stdio;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation, ProtocolVersion,
    ReadResourceRequestParams, ResourceContents,
};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceError, ServiceExt};
use serde_json::{json, Value};

const EXE: &str = env!("CARGO_BIN_EXE_kotone-plugin-steam");

#[derive(Clone)]
struct Host(ProtocolVersion);

impl ClientHandler for Host {
    fn get_info(&self) -> ClientConfig {
        // 像一个会显示 MCP App 的宿主那样声明扩展
        let capabilities: ClientCapabilities = serde_json::from_value(json!({
            "extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}}
        }))
        .unwrap();
        ClientConfig::new(
            capabilities,
            Implementation::new("steam-plugin-test", "1.0.0"),
        )
        .with_protocol_version(self.0.clone())
    }
}

struct Session {
    client: RunningService<RoleClient, Host>,
    child: tokio::process::Child,
}

async fn connect(steam_dir: &std::path::Path, version: ProtocolVersion) -> Session {
    let mut child = tokio::process::Command::new(EXE)
        .env("STEAM_DIR", steam_dir)
        .env("STEAM_LANGUAGE", "schinese")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .expect("起不来 exe");
    let stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take().unwrap();
    let client = tokio::time::timeout(
        Duration::from_secs(20),
        Host(version).serve((stdout, stdin)),
    )
    .await
    .expect("握手超时")
    .expect("握手失败");
    Session { client, child }
}

async fn close(mut s: Session) {
    let _ = s.client.cancel().await;
    // 关了标准输入，服务器自己退出
    let status = tokio::time::timeout(Duration::from_secs(10), s.child.wait())
        .await
        .expect("关了输入以后 exe 没退出")
        .unwrap();
    assert!(status.success(), "{status:?}");
}

async fn call(s: &Session, name: &str, args: Value) -> rmcp::model::CallToolResult {
    let mut params = CallToolRequestParams::new(name.to_string());
    params.arguments = Some(serde_json::from_value(args).unwrap());
    s.client.peer().call_tool(params).await.expect("调用失败")
}

fn text_of(r: &rmcp::model::CallToolResult) -> String {
    let v = serde_json::to_value(r).unwrap();
    v["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

async fn read(s: &Session, uri: &str) -> Result<(String, String, Value), ServiceError> {
    let r = s
        .client
        .peer()
        .read_resource(ReadResourceRequestParams::new(uri))
        .await?;
    let v = serde_json::to_value(&r.contents[0]).unwrap();
    match &r.contents[0] {
        ResourceContents::TextResourceContents {
            text, mime_type, ..
        } => Ok((
            text.clone(),
            mime_type.clone().unwrap_or_default(),
            v["_meta"].clone(),
        )),
        other => panic!("资源不是文字：{other:?}"),
    }
}

#[tokio::test]
async fn handshake_tools_and_resources() {
    let dir = common::fake_steam(&common::temp("mcp"));
    for version in [ProtocolVersion::V_2025_11_25, ProtocolVersion::V_2026_07_28] {
        let s = connect(&dir, version.clone()).await;
        let info = s.client.peer_info().expect("有服务器信息");
        let info = serde_json::to_value(info).unwrap();
        assert_eq!(
            info["serverInfo"]["name"], "kotone-plugin-steam",
            "{version}"
        );
        assert!(info["capabilities"]["tools"].is_object());
        assert!(info["capabilities"]["resources"].is_object());
        assert!(info["capabilities"]["extensions"]["io.modelcontextprotocol/ui"].is_object());
        assert!(info["serverInfo"]["icons"][0]["src"]
            .as_str()
            .unwrap()
            .starts_with("data:image/svg+xml;base64,"));

        // tools/list：四个，都只读，名字是服务器原名
        let tools = s.client.peer().list_all_tools().await.unwrap();
        let tools: Vec<Value> = tools
            .iter()
            .map(|t| serde_json::to_value(t).unwrap())
            .collect();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["library", "game", "recent", "achievements"]);
        for t in &tools {
            assert_eq!(t["annotations"]["readOnlyHint"], true, "{}", t["name"]);
        }
        assert_eq!(tools[0]["_meta"]["ui"]["resourceUri"], "ui://steam/library");
        assert_eq!(tools[0]["_meta"]["ui/resourceUri"], "ui://steam/library");

        // 每个工具：有 structuredContent、有字、不是错误
        for (tool, args) in [
            ("library", json!({"sort": "playtime"})),
            ("game", json!({"appid": 620})),
            ("recent", json!({"limit": 5})),
            ("achievements", json!({"limit": 20})),
        ] {
            let r = call(&s, tool, args).await;
            assert_ne!(r.is_error, Some(true), "{tool}：{}", text_of(&r));
            assert!(
                r.structured_content.is_some(),
                "{tool} 要有 structuredContent"
            );
            assert!(!text_of(&r).is_empty());
        }
        let lib = call(&s, "library", json!({})).await;
        assert_eq!(lib.structured_content.as_ref().unwrap()["total"], 3);
        let recent = call(&s, "recent", json!({"limit": 1})).await;
        assert_eq!(recent.structured_content.as_ref().unwrap()["name"], "Hades");
        let ach = call(&s, "achievements", json!({})).await;
        assert_eq!(
            ach.structured_content.as_ref().unwrap()["achievements"][0]["id"],
            "1145360:ACH_FISH"
        );

        // 参数不对：工具的错误结果（isError），不是协议错误
        let bad = call(&s, "game", json!({"name": "不存在"})).await;
        assert_eq!(bad.is_error, Some(true));
        assert!(text_of(&bad).contains("没找到"));
        // 没有这个工具：协议错误
        let mut params = CallToolRequestParams::new("nope");
        params.arguments = Some(Default::default());
        assert!(s.client.peer().call_tool(params).await.is_err());

        // 页面
        let (html, mime, meta) = read(&s, "ui://steam/library").await.unwrap();
        assert_eq!(mime, "text/html;profile=mcp-app");
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("ui/initialize"));
        assert_eq!(meta["ui"]["prefersBorder"], true);

        // 清单
        let (text, mime, _) = read(&s, "kotone://manifest").await.unwrap();
        assert_eq!(mime, "application/json");
        assert!(text.len() < 64 * 1024, "清单上限 64 KiB");
        let m: Value = serde_json::from_str(&text).unwrap();
        check_manifest(&m, &tools);

        // 没有的资源：-32002
        match read(&s, "ui://steam/nope").await {
            Err(ServiceError::McpError(e)) => assert_eq!(e.code.0, -32002),
            other => panic!("应当是 -32002：{other:?}"),
        }

        // resources/list 两个都列了
        let list = s.client.peer().list_all_resources().await.unwrap();
        let uris: Vec<String> = list.iter().map(|r| r.uri.clone()).collect();
        assert_eq!(uris, vec!["ui://steam/library", "kotone://manifest"]);
        close(s).await;
    }
}

/// 照契约（Kotone 插件标准 0.1）第 2、3 节核对一份清单。
fn check_manifest(m: &Value, tools: &[Value]) {
    let known = ["standard", "games", "events", "watches", "risk"];
    for key in m.as_object().unwrap().keys() {
        assert!(
            known.contains(&key.as_str()),
            "清单里有标准没有的字段 {key}"
        );
    }
    assert_eq!(m["standard"], "0.1");
    assert_eq!(m["games"], json!([]));
    let events = m["events"].as_array().unwrap();
    let names: Vec<&str> = events.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["recently_played", "achievement_unlocked"]);
    for e in events {
        for key in e.as_object().unwrap().keys() {
            assert!(
                ["name", "label", "data"].contains(&key.as_str()),
                "事件里多了 {key}"
            );
        }
    }
    let watches = m["watches"].as_array().unwrap();
    assert_eq!(watches.len(), 2);
    let watch_keys = [
        "event",
        "tool",
        "arguments",
        "everySeconds",
        "compare",
        "field",
        "to",
        "list",
        "id",
    ];
    for w in watches {
        for key in w.as_object().unwrap().keys() {
            assert!(watch_keys.contains(&key.as_str()), "观察项里多了 {key}");
        }
        assert!(names.contains(&w["event"].as_str().unwrap()));
        let tool = tools.iter().find(|t| t["name"] == w["tool"]).unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert!(w["everySeconds"].as_u64().unwrap() >= 60);
    }
    assert_eq!(watches[0]["compare"], "changed");
    assert_eq!(watches[0]["field"], "lastPlayed");
    assert_eq!(watches[1]["compare"], "new");
    assert_eq!(watches[1]["list"], "achievements");
    assert_eq!(watches[1]["id"], "id");
}

/// 观察项真按清单调工具时，结果里有它要的字段（changed 的 field、new 的 list 和每个元素的 id，
/// 以及事件 `data` 里登记的字段）。
#[tokio::test]
async fn watches_find_their_fields() {
    let dir = common::fake_steam(&common::temp("mcp-watches"));
    let s = connect(&dir, ProtocolVersion::V_2025_11_25).await;
    let (text, _, _) = read(&s, "kotone://manifest").await.unwrap();
    let m: Value = serde_json::from_str(&text).unwrap();
    for w in m["watches"].as_array().unwrap() {
        let r = call(&s, w["tool"].as_str().unwrap(), w["arguments"].clone()).await;
        let sc = r.structured_content.unwrap();
        let event = m["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == w["event"])
            .unwrap();
        let data: Vec<&String> = event["data"].as_object().unwrap().keys().collect();
        match w["compare"].as_str().unwrap() {
            "changed" => {
                let field = w["field"].as_str().unwrap();
                assert!(sc[field].is_u64(), "{field}：{sc}");
                for key in data
                    .iter()
                    .filter(|k| !["from", "to"].contains(&k.as_str()))
                {
                    assert!(!sc[key.as_str()].is_null(), "顶层缺 {key}");
                }
            }
            "new" => {
                let list = sc[w["list"].as_str().unwrap()].as_array().unwrap();
                assert!(!list.is_empty());
                for item in list {
                    assert!(item[w["id"].as_str().unwrap()].is_string());
                    for key in &data {
                        assert!(item.get(key.as_str()).is_some(), "元素缺 {key}：{item}");
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    close(s).await;
}

/// `STEAM_DIR` 指到不是 Steam 的地方：工具回错误结果（Kotone 的观察项照这个退避、停下并显示原因），不去找真的 Steam。
#[tokio::test]
async fn no_steam_is_a_tool_error() {
    let dir = common::temp("mcp-nothing");
    std::fs::create_dir_all(&dir).unwrap();
    let s = connect(&dir, ProtocolVersion::V_2025_11_25).await;
    let r = call(&s, "library", json!({})).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text_of(&r).contains("STEAM_DIR"), "{}", text_of(&r));
    // 清单和页面照样有
    assert!(read(&s, "kotone://manifest").await.is_ok());
    close(s).await;
}
