# 当前架构

这是一个本地单用户资料库。Rust 服务在同一地址提供静态 React 应用和 JSON API，可在独立的回环地址启用 MCP。不需要 `game-database` 运行。项目不扫描文件系统，附件来自用户显式上传。

| 边界 | 职责 |
| --- | --- |
| [服务入口](../src/main.rs) | 打开一份数据目录与仓库刷新任务，挂载 `/api` 和 `frontend/dist`，可启动同进程的 MCP 监听器。默认只监听 Web 回环地址。 |
| [资料接口](../src/api.rs)、[共享资料操作](../src/library.rs)、[存储](../src/store.rs) | Web 与 MCP 复用合集、列表、条目、标签、作者操作及删除事务。条目字段和关联在同一事务写入，复合外键拒绝跨合集挂接。应用打开数据库时自动升级结构，新增副标题默认为空，不猜测旧标题的拆分方式。 |
| [MCP 监听](../src/mcp/mod.rs)、[工具](../src/mcp/tools.rs) | `rmcp` 提供无会话的 Streamable HTTP。HTTP 层校验回环 Host、Origin 与令牌，工具根据令牌权限发现与执行。版本校验、删除预览以及原件流式传输共享同一份资料库；确认凭据和传输票据仅保存在进程内。 |
| [附件](../src/attachments.rs) | 上传字节先落临时文件；校验预览类型，使用独立存储键而不是用户文件名。分别提供下载、按需预览及封面选择。 |
| [GitHub](../src/github.rs) | 从已保存链接生成仓库标识，后台查公开 API。持久缓存和重试时间在 SQLite，读写条目不等网络。 |
| [React 应用](../frontend/src/App.tsx) | 按合集分组的侧栏决定搜索范围。卡片和编辑器使用同一 HTTP 服务；[附件查看器](../frontend/src/Attachments.tsx) 只为当前点开的文件挂载。Astryx 提供应用框架和基础控件；[合集导航和搜索](../frontend/src/CatalogControls.tsx)及[详情面板](../frontend/src/ui.tsx)使用项目内 Motion UI 组件的适配实现与共享动效参数。 |
| [卡片瀑布流](../frontend/src/MasonryGallery.tsx) | 观察容器宽度和卡片高度，按条目源顺序依次排入最短列；封面加载或容器尺寸改变后就地重排，不重新挂载附件或改变键盘顺序。 |

## 运行边界

从项目根目录启动。默认数据目录是 `data/`，内含 `library.sqlite3`、`attachments/` 和实例锁；用 `PERSONAL_DATABASE_DATA_DIR` 更换。文件与 SQLite 共同构成可恢复的数据，停服后备份整个目录。`PERSONAL_DATABASE_ADDR` 的默认值为 `127.0.0.1:4318`。仅开发模式用 Vite 代理 Web API；生产构建由 Rust 服务返回。MCP 默认禁用，仅在 `PERSONAL_DATABASE_MCP_ADDR` 指定回环地址且配置令牌时启动，不经由 Web 地址或 Vite 转发。无远端后端、用户账户或私有仓库令牌；MCP 令牌不保护 Web API。

## 当前规格

- [资料组织、展示、附件与仓库状态](specs/personal-library.md)
- [MCP 接入、读写与删除契约](specs/mcp.md)
- [构建、启动与验证命令](../README.md)
