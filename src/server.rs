//! MCP 服务器（rmcp 的服务端，stdio）：四个只读工具、两个资源（页面 `ui://steam/library` 和 Kotone 清单
//! `kotone://manifest`）。工具、资源都用协议原样的 JSON 写，再交给 rmcp 的类型（和 Kotone 的测试服务器一样）。

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{json, Map, Value};

use crate::{manifest, tools};

pub const NAME: &str = "kotone-plugin-steam";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// MCP Apps 扩展（SEP-1724 的 `extensions`）。
const UI_EXTENSION: &str = "io.modelcontextprotocol/ui";
/// MCP App 的 HTML 资源类型。
pub const APP_MIME: &str = "text/html;profile=mcp-app";

const PAGE_HTML: &str = include_str!("../app/library.html");

/// 给对方模型的服务器说明。
const INSTRUCTIONS: &str = "只读这台电脑上 Steam 的本机文件：装了哪些游戏（steam.library）、一个游戏的详情（steam.game）、最近玩的（steam.recent）、最近解锁的成就（steam.achievements）。不联网，不改 Steam 的任何东西，不能启动游戏。时间是 Unix 秒，时长是分钟。\nRead-only access to the local Steam files on this PC: installed games, playtime, recently played and recently unlocked achievements. No network, no changes, cannot launch games.";

/// 一个原创的图标（一摞游戏盒；不用 Steam 的商标）。
const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#2b3a55"/><rect x="14" y="16" width="10" height="34" rx="2" fill="#8fb3ff"/><rect x="27" y="12" width="10" height="38" rx="2" fill="#c7d7ff"/><rect x="41" y="18" width="10" height="32" rx="2" transform="rotate(12 46 34)" fill="#ffd27a"/><rect x="10" y="50" width="44" height="4" rx="2" fill="#c7d7ff"/></svg>"##;

/// 页面（版本号填进去）。
pub fn page_html() -> String {
    PAGE_HTML.replace("{{VERSION}}", VERSION)
}

fn icon_data_uri() -> String {
    format!("data:image/svg+xml;base64,{}", base64(ICON_SVG.as_bytes()))
}

/// 标准 base64（就这一处用，不为它加依赖）。
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `resources/list` 的资源。
fn resources() -> Value {
    json!([
        {
            "uri": tools::PAGE,
            "name": "steam-library",
            "title": "Steam 库",
            "description": "装了的游戏（按最近玩 / 时长排序），点一个看详情",
            "mimeType": APP_MIME,
        },
        {
            "uri": manifest::URI,
            "name": "kotone-manifest",
            "title": "Kotone 清单",
            "description": "Kotone 插件标准 0.2 的清单：工具、事件、状态、页面和观察项（别的宿主可以不管它）",
            "mimeType": manifest::MIME,
        }
    ])
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 工具的结果（协议原样的 JSON）。
pub fn tool_result(outcome: tools::Outcome) -> Value {
    match outcome {
        Ok(out) => json!({
            "content": [{"type": "text", "text": out.text}],
            "structuredContent": out.structured,
            "isError": false,
        }),
        Err(message) => json!({
            "content": [{"type": "text", "text": message}],
            "isError": true,
        }),
    }
}

#[derive(Clone, Default)]
pub struct Server;

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .build();
        capabilities.extensions = Some(
            serde_json::from_value(json!({UI_EXTENSION: {"mimeTypes": [APP_MIME]}}))
                .expect("扩展的写法对"),
        );
        let info: Implementation = serde_json::from_value(json!({
            "name": NAME,
            "title": "Steam",
            "version": VERSION,
            "description": "只读本机 Steam 的库、时长、最近玩和成就",
            "websiteUrl": "https://github.com/l1veIn/kotone-plugin-steam",
            "icons": [{"src": icon_data_uri(), "mimeType": "image/svg+xml"}],
        }))
        .expect("服务器信息的写法对");
        ServerConfig::new(capabilities)
            .with_server_info(info)
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = tools::list()
            .into_iter()
            .map(|t| serde_json::from_value(t).expect("工具的写法对"))
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args: Map<String, Value> = request.arguments.unwrap_or_default();
        let name = request.name.to_string();
        // 读文件是同步的：放到阻塞线程上，不卡住 stdio 的收发
        let outcome = tokio::task::spawn_blocking(move || tools::call(&name, &args, now()))
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        let Some(outcome) = outcome else {
            return Err(ErrorData::invalid_params(
                format!("没有这个工具：{}", request.name),
                None,
            ));
        };
        serde_json::from_value::<CallToolResult>(tool_result(outcome))
            .map(Into::into)
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let list = serde_json::from_value(resources()).expect("资源的写法对");
        Ok(ListResourcesResult::with_all_items(list))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let contents = match request.uri.as_str() {
            tools::PAGE => json!({
                "uri": tools::PAGE,
                "mimeType": APP_MIME,
                "text": page_html(),
                // 页面不连任何网址（不写 csp = 什么都不放行），要边框（聊天卡片里好看）
                "_meta": {"ui": {"prefersBorder": true}},
            }),
            manifest::URI => json!({
                "uri": manifest::URI,
                "mimeType": manifest::MIME,
                "text": manifest::text(),
            }),
            other => {
                return Err(ErrorData::resource_not_found(
                    format!("没有这个资源：{other}"),
                    None,
                ))
            }
        };
        serde_json::from_value::<ReadResourceResult>(json!({"contents": [contents]}))
            .map(Into::into)
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn rmcp_accepts_our_json() {
        let _ = Server.get_info();
        for t in tools::list() {
            let _: rmcp::model::Tool = serde_json::from_value(t).unwrap();
        }
        let _: Vec<rmcp::model::Resource> = serde_json::from_value(resources()).unwrap();
        let ok = tool_result(Ok(tools::Output {
            text: "x".into(),
            structured: json!({"a": 1}),
        }));
        let parsed: CallToolResult = serde_json::from_value(ok).unwrap();
        assert_eq!(parsed.structured_content, Some(json!({"a": 1})));
        let err: CallToolResult = serde_json::from_value(tool_result(Err("坏了".into()))).unwrap();
        assert_eq!(err.is_error, Some(true));
    }

    #[test]
    fn page_has_no_remote_resources() {
        let html = page_html();
        assert!(html.contains(VERSION));
        assert!(!html.contains("{{VERSION}}"));
        for bad in ["http://", "https://", "src=\"//", "<link"] {
            assert!(!html.contains(bad), "页面里不该有 {bad}");
        }
    }
}
