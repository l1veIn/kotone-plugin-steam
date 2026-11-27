# kotone-plugin-steam

[Kotone](https://github.com/l1veIn/kotone) 的 Steam 插件：只读这台电脑上 Steam 的本机文件，告诉她（和你）装了哪些游戏、玩了多久、最近玩的什么、最近解锁了哪些成就。

它是一个普通的 **MCP 服务器**（stdio）+ 一个 **MCP App** 页面 + 一份 **Kotone 清单**，只走 Kotone 插件标准 0.1 的外层协议，不依赖 Kotone 的任何代码。所以 Claude Desktop、VS Code 这类 MCP 宿主也能直接用它的工具和页面。

- 单个 exe（Rust），不用装 Node、Python；
- **不联网**，不要 Steam Web API Key；
- **只读**，不改 Steam 的任何文件，不能启动游戏；
- MIT 许可证。

## 有什么

### 工具（都标了只读 `readOnlyHint: true`，都返回 `structuredContent` + 一段给人看的字）

| 工具 | 做什么 | 参数 |
| --- | --- | --- |
| `library` | 装了哪些游戏：名字、appid、大小、装在哪、最后更新、总时长、最近玩 | `query` 按名字筛选；`sort` = `recent`（默认）/ `playtime` / `name` / `size`；`limit`（默认 100，最多 500） |
| `game` | 一个游戏的详情：装没装、大小、总时长、近两周时长、最近玩、成就进度和最近解锁的 5 个 | `appid`，或者 `name`（可以只写一部分） |
| `recent` | 最近玩的游戏（含没装的）；结果顶层的 `appid` / `name` / `lastPlayed` 是最近那一个 | `limit`（默认 10，最多 50） |
| `achievements` | 最近解锁的成就（最近的在前）；给 `appid` 只看这个游戏，另带解锁了几个、一共几个 | `appid`；`limit`（默认 20，最多 100） |

在 Kotone 里工具名会变成 `<你给的名字>.<原名>`，例如 `steam.library`。时间是 Unix 秒（没有 = `null`），时长是分钟，大小是字节。

### 页面 `ui://steam/library`

库（按最近玩 / 时长排序、搜索），点一个看详情（时长、大小、成就进度、最近解锁）。照 MCP Apps 规范（`text/html;profile=mcp-app`，工具的 `_meta.ui.resourceUri`），跟着宿主的明暗主题和语言（中文 / 英文）。页面是一个自带的 HTML，不连任何网址、不引外部脚本；聊天卡片里显示前 6 个，点“打开”看全部。

### Kotone 清单 `kotone://manifest`

给 Kotone 的事件（别的宿主不认识这个资源，不管它就是了）。下表按你在 Kotone 里把它叫 `steam` 写（事件的完整名字是 `<插件 id>.<名字>`）：

| 事件 | 什么时候 | 数据 |
| --- | --- | --- |
| `steam.recently_played` | 最近玩的记录变了（玩了一个游戏） | `from` / `to`（最近玩的时间）、`appid`、`name` |
| `steam.achievement_unlocked` | 解锁了新成就 | `appid`、`game`、`name`、`description`、`unlockedAt` |

两个事件都由观察项产生（Kotone 每 120 秒调一次 `recent` / `achievements`，比较前后两次的结果），默认关，要在 Kotone 的插件页“事件”一块里自己打开；事件只进你的自动化（“当……的时候”）。清单全文见 [`src/manifest.rs`](src/manifest.rs)。

## 加进 Kotone

1. 下载或自己编出 `kotone-plugin-steam.exe`，放在一个固定的地方（例如 `C:\Tools\`）。
2. Kotone 左侧栏「插件」→ 加第三方插件，粘贴：

   ```json
   { "mcpServers": { "steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe" } } }
   ```

   或者直接在 `KOTONE_HOME/mcp.json` 的 `mcpServers` 里加一行 `"steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe" }`。
3. 信任它一次（它会在你电脑上运行这个 exe，不连网址、不要 Key）。

Claude Desktop、VS Code 的写法一样（`mcpServers` / `servers` 里一项，`command` 是 exe 的完整路径）。

Steam 不在默认位置、或者想指定成就名字的语言，可以加环境变量：

```json
"steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe", "env": { "STEAM_DIR": "D:\\Steam", "STEAM_LANGUAGE": "english" } }
```

- `STEAM_DIR`：只看这个 Steam 目录（设了就不再看注册表）；
- `STEAM_LANGUAGE`：成就名字的语言（Steam 的语言名：`schinese`、`english`、`japanese`……）。不设就照 Steam 客户端自己的语言，没有再退回简体中文、英文。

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

**不读、不交出**：账号名、昵称、好友、聊天、登录凭据（`loginusers.vdf` 和 `localconfig.vdf` 里有这些，解析的时候顺带读过，只留上表里的几项，不记日志、不存）；游戏本身的文件和进程；不联网、不上传任何东西。

成就只有在**这台电脑上**加载过这个游戏的统计时 Steam 才会缓存；没有缓存的游戏，`game` 里的成就是 `null`（“不知道”，不是“一个都没解锁”）。文件读到一半（Steam 正在写）当读不了，不猜数字。

## 编译和测试

```sh
cargo build --release   # target/release/kotone-plugin-steam.exe
cargo test              # 单元测试 + 起 exe 用 MCP 客户端跑一遍
cargo clippy --all-targets -- -D warnings
```

要 Rust 1.88 以上。测试用的 Steam 目录全部是合成的（`tests/fixtures/` 的文本文件 + 测试里现写的二进制缓存），不读任何人真实的 Steam。

## 以后

- 没装的游戏的名字：现在只能从成就缓存里补，补不到就写 `appid 570`（完整的名字在 `appcache/appinfo.vdf`，格式复杂、版本多，先不读）；
- 工具的 `outputSchema`；
- 宿主普遍支持 MCP Events（SEP-3415）以后，改成直接推事件，不用 Kotone 轮询；
- 成就图标（要连 Steam 的 CDN，和“不联网”冲突，先不做）；
- 只在 Windows 上验过（macOS / Linux 的默认位置写了，没测）。

## 参考

- 成就缓存的结构、二进制 KeyValues 的类型、`loginusers.vdf` 选账号的规则：[NxLibrary](https://github.com/Bium23/NxLibrary)（MIT），`Sources/NXLibraryCore/Steam/SteamAchievementReader.swift`、`SteamBinaryKeyValues.swift`、`SteamKeyValues.swift`、`SteamPlaytimeReader.swift`。代码是照着思路用 Rust 重写的，没有照抄。
- MCP Apps 规范和宿主的握手顺序：[modelcontextprotocol/ext-apps](https://github.com/modelcontextprotocol/ext-apps)（2026-01-26 版）。
- MCP 服务端：[rmcp](https://crates.io/crates/rmcp)（官方 Rust SDK）。

---

## English

A read-only Steam plugin for [Kotone](https://github.com/l1veIn/kotone), and a plain MCP server (stdio) that any MCP host can use. It reads only local Steam files — library folders, app manifests, `localconfig.vdf` playtime, and the achievement caches in `appcache/stats` — and never touches the network, never needs a Steam Web API key, and never writes anything.

- Tools (all `readOnlyHint: true`, all with `structuredContent`): `library`, `game`, `recent`, `achievements`.
- MCP App: `ui://steam/library` (library sorted by recent / playtime, click a game for details). Self-contained HTML, no external requests, follows the host theme and locale.
- Kotone manifest (`kotone://manifest`, Kotone plugin standard 0.1): two events, `recently_played` and `achievement_unlocked`, produced by Kotone polling the read-only tools every 120 s. Other hosts can ignore it.

Build with `cargo build --release` and point your host's `mcpServers` entry at the exe: `"steam": { "command": "C:\\Tools\\kotone-plugin-steam.exe" }`. Optional env: `STEAM_DIR` (use this Steam folder only), `STEAM_LANGUAGE` (achievement name language, e.g. `english`). Account names, persona names, friends and chat data are parsed in passing but never returned or stored. MIT licensed.
