//! Kotone 的 Steam 插件：一个只读本机 Steam 文件的 MCP 服务器（stdio），带一个 MCP App 页面
//! （`ui://steam/library`）和符合 Kotone 插件标准 0.2 的清单（`plugin.toml` / `kotone://manifest`）。
//!
//! 只靠外层协议（MCP + MCP Apps + 清单），不依赖 Kotone 的任何代码；别的 MCP 宿主（Claude Desktop、
//! VS Code……）也能直接用它的工具和页面。

pub mod achievements;
pub mod manifest;
pub mod server;
pub mod steam;
pub mod text;
pub mod tools;
pub mod vdf;
