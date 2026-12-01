# 个人资料库

本地单用户 Web 应用，用合集和列表整理文章、链接、插画及其附件。服务和数据均独立于游戏素材库；只有获取公开 GitHub 仓库指标需要外网。

## 启动

准备 Rust stable 和 Node.js 24（含 npm），在本项目根目录运行：

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked
```

打开 <http://127.0.0.1:4318>。停止服务按 `Ctrl+C`。前端只需在首次启动或修改后重新构建。若单独开发界面，可保持后端运行，另开终端执行 `npm --prefix frontend run dev`，打开 Vite 输出的地址。

## 试用一条资料

1. 新建合集，再建「待读」「参考」两张列表。在「标签管理」建 `graphics` 标签，添加 `zh-CN` 别名「图形学」。
2. 在侧栏的「作者管理」建作者（如 `lin_yu`），填写显示名和链接。作者可在其他合集复用，标签不可以。
3. 新建条目，勾选两张列表、标签和作者。粘贴仓库链接后直接保存；仓库指标在后台更新。现在搜索「图形学」也能找到它。
4. 在编辑器添加文件。已上传的图片可「设为封面」；将卡片类型改为「插画」可显示图片完整高度。附件默认只列名称、大小和可用操作，点「预览」才读取其内容。Office、PSD 和其他不支持的格式只提供下载原件。

## 数据与备份

默认监听 `127.0.0.1:4318`，从启动目录读取 `frontend/dist/`，数据放在 `data/`。可用 `PERSONAL_DATABASE_ADDR` 更改监听地址，`PERSONAL_DATABASE_DATA_DIR` 指定独立数据目录。同一目录只允许一个服务进程打开。此应用没有账户认证，不要直接暴露在公网。

**备份请先停止服务，再复制整个数据目录。** `library.sqlite3` 保存条目与关系，`attachments/` 保存文件原件；只复制 SQLite 不包含附件。

## MCP 接入

MCP 默认关闭。设置 `PERSONAL_DATABASE_MCP_ADDR=127.0.0.1:4319`，再通过环境变量配置至少一个高熵令牌并重启服务。客户端连接 `http://127.0.0.1:4319/mcp`，使用 Streamable HTTP 与对应的 Bearer 令牌。`PERSONAL_DATABASE_MCP_READ_TOKEN` 只读，`PERSONAL_DATABASE_MCP_WRITE_TOKEN` 可创建和编辑，`PERSONAL_DATABASE_MCP_DELETE_TOKEN` 额外允许删除。需要接入智能助手时，参见[英文技能](skills/personal-database-mcp/SKILL.md)。

## 开发与验证

- [模块与数据流](doco/architecture.md) · [条目、附件与 GitHub 契约](doco/specs/personal-library.md) · [MCP 契约](doco/specs/mcp.md)
- 后端：`cargo fmt --check`、`cargo test --locked`。
- 浏览器：先 `cargo build --locked` 并完成前端构建，再执行 `npm --prefix frontend run test:e2e`。首次使用 Playwright 时可在 `frontend/` 运行 `npx playwright install chromium`。测试使用临时数据目录。
