# 开发与运行

## 本地开发

按 [README](../README.md) 构建并启动 Rust 服务。修改界面时，保持 Rust 服务运行，另开一个终端：

```sh
npm --prefix frontend run dev
```

打开 Vite 输出的地址。Vite 将 API 请求代理到 Rust 服务；如果修改了 Web 监听地址，两个进程应使用同一个 `PERSONAL_DATABASE_ADDR`。

## 验证

在仓库根目录运行：

```sh
cargo fmt --check
cargo test --locked
```

首次运行浏览器测试前，在 `frontend/` 目录执行 `npx playwright install chromium`。然后从仓库根目录构建并运行：

```sh
cargo build --locked
npm --prefix frontend run build
npm --prefix frontend run test:e2e
```

浏览器测试使用临时数据目录，不访问已有资料库。

间距审计使用 [`better-layout`](../.agents/skills/better-layout/SKILL.md)（[上游版本 `672ae44`](https://github.com/jakubkrehel/skills/tree/672ae44ace6aaed65b86cbb1e2fd6fbea0e79578/skills/better-layout)）。Pi 信任项目后会读取 [`.pi/mcp.json`](../.pi/mcp.json)，通过 Playwright MCP 启用隔离的本机 Chrome。若配置是在会话中添加的，执行 `/reload` 或重开 Pi；审计时仍使用临时资料库。

## 数据与备份

- 默认 Web 地址是 `127.0.0.1:4318`，可通过 `PERSONAL_DATABASE_ADDR` 更改。Web API 没有账户认证；不要直接暴露到公网。
- `PERSONAL_DATABASE_DATA_DIR` 可替换默认的 `data/`。同一个目录只允许一个服务进程打开。
- 备份时先停止服务，再复制整个数据目录。`library.sqlite3` 保存条目、关系和分享任务，`attachments/` 保存原件，`share/` 保存任务正在使用的 ZIP 和暂存文件；仅备份 SQLite 会漏掉文件。
- 若只是把正常资料分享给他人，用 Web「整库分享」。分享 ZIP 不包含回收站、实例配置或任务记录，不能替代备份。上传和导入可能同时需要保存 ZIP 和解出的原件，先检查数据盘的可用空间。
- 如需独立的回环 MCP 监听器，见 [MCP 启用与权限](specs/mcp.md#启用与权限)。MCP 令牌不保护 Web API。
