---
name: steam-library
description: 玩家询问 Steam 已装游戏、游玩时长、最近游玩记录或游戏成就时先读这个技能。
---

# Steam 库

使用 `steam.*` 系列只读工具查询本机 Steam 数据（不联网、不修改文件、不启动游戏）：

- `steam.library`：列出已安装的 Steam 游戏，支持 `query`（按名称筛选）、`sort`（`recent` / `playtime` / `name` / `size`）和 `limit`。
- `steam.game`：按 `appid` 或 `name` 查询单个游戏的安装路径、大小、总时长、近两周时长与最近解锁的成就。
- `steam.recent`：按最近游玩时间列出最近玩过的游戏（含未安装但有记录的游戏）。
- `steam.achievements`：列出最近解锁的成就；传 `appid` 可查看指定游戏的成就解锁进度。
