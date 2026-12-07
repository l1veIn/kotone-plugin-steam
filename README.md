# kotone-plugin-steam

[Kotone](https://github.com/l1veIn/kotone) 的 Steam 插件：只读这台电脑上 Steam 的本机文件，告诉她（和你）装了哪些游戏、玩了多久、最近玩的什么、最近解锁了哪些成就。

它是一个普通的 **MCP 服务器**（stdio）+ 一个 **MCP App** 页面 + 一份 **Kotone 插件标准 0.2** 清单（`plugin.toml` 与 `kotone://manifest`），不依赖 Kotone 的任何代码。所以 Claude Desktop、VS Code 这类 MCP 宿主也能直接用它的工具和页面。

- 单个 exe（Rust），不用装 Node、Python；
- **不联网**，不需要 Steam Web 接口 Key；
- **只读**，不改 Steam 的任何文件，不能启动游戏；
- MIT 许可证。

## 有什么

### 工具（都标了只读 `readOnlyHint: true`，都返回 `structuredContent` + 一段给人看的字）

| 工具 | 做什么 | 参数 |
| --- | --- | --- |
| `steam.library` | 装了哪些游戏：名字、appid、大小、装在哪、最后更新、总时长、最近玩 | `query` 按名字筛选；`sort` = `recent`（默认）/ `playtime` / `name` / `size`；`limit`（默认 100，最多 500） |
| `steam.game` | 一个游戏的详情：装没装、大小、总时长、近两周时长、最近玩、成就进度和最近解锁的 5 个 | `appid`，或者 `name`（可以只写一部分） |
| `steam.recent` | 最近玩的游戏（含没装的）；结果顶层的 `appid` / `name` / `lastPlayed` 是最近那一个 | `limit`（默认 10，最多 50） |
| `steam.achievements` | 最近解锁的成就（最近的在前）；给 `appid` 只看这个游戏，另带解锁了几个、一共几个 | `appid`；`limit`（默认 20，最多 100） |

时间是 Unix 秒（没有 = `null`），时长是分钟，大小是字节。

### 页面 `ui://steam/library`

库（按最近玩 / 时长排序、搜索），点一个看详情（时长、大小、成就进度、最近解锁）。照 MCP Apps 规范（`text/html;profile=mcp-app`，工具的 `_meta.ui.resourceUri`），跟着宿主的明暗主题和语言（中文 / 英文）。页面是一个自带的 HTML（`app/library.html`），不连任何网址、不引外部资源；聊天卡片里显示前 6 个，点“打开”看全部。

### Kotone 清单 `plugin.toml` / `kotone://manifest`

插件 id 为 `steam`（在 Kotone 的 `mcp.json` 里必须起名 `"steam"` 才能完整走桥）。两个事件均挂在默认关闭的数据开关 `activity`（“玩游戏与成就动态”）下：

| 事件 | 什么时候 | 数据 |
| --- | --- | --- |
| `steam.recently_played` | 最近玩的记录变了（玩了一个游戏） | `from` / `to`（最近玩的时间）、`appid`、`name` |
| `steam.achievement_unlocked` | 解锁了新成就 | `id`、`appid`、`game`、`name`、`description`、`unlockedAt` |

两个事件都由观察项（`[[watches]]`）产生：Kotone 每 120 秒调一次 `steam.recent` / `steam.achievements`，比较前后两次的结果并写入共享状态表 `watches.*`。清单全文见 [`plugin.toml`](plugin.toml)。

## 加进 Kotone

### 方式一：通过插件市场或 CLI 安装（推荐）

```sh
kotone-cli plugin install @kotone-plugins/steam
# 或从 GitHub Releases 直装：
kotone-cli plugin install https://github.com/l1veIn/kotone-plugin-steam
```

### 方式二：手动配置

1. 下载或自己编出 `kotone-plugin-steam.exe`，放在一个固定的地方（例如 `C:\Tools\`）。
2. 在 `KOTONE_HOME/mcp.json` 的 `mcpServers` 里加一项 `"steam"`（名字必须和清单 `id = "steam"` 一致）：

   ```json
   { "mcpServers": { "steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe" } } }
   ```

3. 在 Kotone 插件页信任它一次（它只在本机读 Steam 文件，不联网、不要 Key）。

Steam 不在默认位置、或者想指定成就名字的语言，可以加环境变量：

```json
"steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe", "env": { "STEAM_DIR": "D:\\Steam", "STEAM_LANGUAGE": "english" } }
```

- `STEAM_DIR`：只看这个 Steam 目录（设了就不再看注册表）；
- `STEAM_LANGUAGE`：成就名字的语言（Steam 的语言名：`schinese`、`english`……）。不设就照 Steam 客户端自己的语言，没有再退回简体中文、英文。

## 读哪些文件

Steam 装在哪：注册表 `HKCU\Software\Valve\Steam\SteamPath`（没有再看 `HKLM\SOFTWARE\WOW6432Node\Valve\Steam` 和 `Program Files`）。然后只读：

| 文件 | 拿什么 |
| --- | --- |
| `steamapps/libraryfolders.vdf` | 有哪些库（游戏装在哪几块盘上） |
| `<库>/steamapps/appmanifest_<appid>.acf` | 装了的游戏：appid、名字、文件夹、大小、最后更新、装完没有 |
| `config/loginusers.vdf` | 最近登录的是哪个账号（只用它的账号号找下面两份文件） |
| `userdata/<账号>/config/localconfig.vdf` | 每个游戏的 `Playtime`、`Playtime2wks`、`LastPlayed` |
| `appcache/stats/UserGameStatsSchema_<appid>.bin` | 这个游戏有哪些成就（名字、说明）、游戏名 |
| `appcache/stats/UserGameStats_<账号>_<appid>.bin` | 这个账号解锁了哪些、什么时候 |

**不读、不交出**：账号名、昵称、好友、聊天、登录信息（`loginusers.vdf` 和 `localconfig.vdf` 里有这些，解析的时候顺带读过，只留上表里的几项，不记日志、不存）；游戏本身的文件和进程；不联网、不上传任何东西。

成就只有在**这台电脑上**加载过这个游戏的统计时 Steam 才会缓存；没有缓存的游戏，`steam.game` 里的成就是 `null`（“不知道”，不是“一个都没解锁”）。文件读到一半（Steam 正在写）当读不了，不猜数字。

## 编译和测试

```sh
cargo build --release   # target/release/kotone-plugin-steam.exe
cargo test              # 单元测试 + 起 exe 用 MCP 客户端跑一遍
cargo clippy --all-targets -- -D warnings
```

要 Rust 1.88 以上。测试用的 Steam 目录全部是合成的（`tests/fixtures/` 的文本文件 + 测试里现写的二进制缓存），不读任何人真实的 Steam。

## 参考

- 成就缓存的结构、二进制 KeyValues 的类型、`loginusers.vdf` 选账号的规则：[NxLibrary](https://github.com/Bium23/NxLibrary)（MIT）。
- MCP Apps 规范和宿主的握手顺序：[modelcontextprotocol/ext-apps](https://github.com/modelcontextprotocol/ext-apps)（2026-01-26 版）。
- MCP 服务端：[rmcp](https://crates.io/crates/rmcp)（官方 Rust SDK）。

---

## English

A read-only Steam plugin for [Kotone](https://github.com/l1veIn/kotone) following **Kotone Plugin Standard 0.2**, and a plain MCP server (stdio) that any MCP host can use. It reads only local Steam files — library folders, app manifests, `localconfig.vdf` playtime, and achievement caches in `appcache/stats` — and never touches the network, never needs a Steam Web key, and never writes anything.

- Tools (all `readOnlyHint: true`, all with `structuredContent`): `steam.library`, `steam.game`, `steam.recent`, `steam.achievements`.
- MCP App: `ui://steam/library` (`app/library.html`, sorted by recent / playtime, click a game for details). Self-contained HTML, no external requests, follows host theme and locale.
- Kotone manifest (`plugin.toml` / `kotone://manifest`, `manifest_version = 2`, `id = "steam"`): two events, `steam.recently_played` and `steam.achievement_unlocked`, produced by Kotone `[[watches]]` polling the read-only tools every 120 s under the opt-in `activity` source.

Install via `kotone-cli plugin install @kotone-plugins/steam` or `kotone-cli plugin install https://github.com/l1veIn/kotone-plugin-steam`. MIT licensed.
