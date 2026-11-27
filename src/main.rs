//! `kotone-plugin-steam.exe`：经标准输入输出说 MCP。由 MCP 宿主（Kotone、Claude Desktop……）启动，不用自己开。

use rmcp::ServiceExt;

const HELP: &str = "kotone-plugin-steam：只读本机 Steam 文件的 MCP 服务器（stdio）。
由 MCP 宿主启动，例如在 Kotone 的 mcp.json 里写：
  \"steam\": { \"command\": \"C:\\路径\\kotone-plugin-steam.exe\" }

环境变量：
  STEAM_DIR       只看这个 Steam 目录（不看注册表）
  STEAM_LANGUAGE  成就名字的语言（schinese、english……；默认照 Steam 客户端）";

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("--version" | "-V") => {
            println!(
                "{} {}",
                kotone_plugin_steam::server::NAME,
                kotone_plugin_steam::server::VERSION
            );
            return;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return;
        }
        Some(other) => {
            eprintln!("不认识的参数：{other}\n\n{HELP}");
            std::process::exit(2);
        }
        None => {}
    }
    let running = match kotone_plugin_steam::server::Server
        .serve(rmcp::transport::stdio())
        .await
    {
        Ok(running) => running,
        Err(e) => {
            eprintln!("MCP 握手失败：{e}");
            std::process::exit(1);
        }
    };
    let _ = running.waiting().await;
}
