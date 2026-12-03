# 当前架构

这是一个本地单用户资料库。Rust 服务在同一地址提供静态 React 应用和 JSON API，可在独立的回环地址启用 MCP。不需要 `game-database` 运行。项目不扫描文件系统，附件来自用户显式上传。

| 边界 | 职责 |
| --- | --- |
| [服务入口](../src/main.rs) | 打开一份数据目录与仓库刷新任务，挂载 `/api` 和 `frontend/dist`，可启动同进程的 MCP 监听器。默认只监听 Web 回环地址。 |
| [资料接口](../src/api.rs)、[共享资料操作](../src/library.rs)、[存储](../src/store.rs) | Web 与 MCP 复用合集、列表、条目、标签、作者操作及删除事务。条目字段和关联在同一事务写入，复合外键拒绝跨合集挂接。普通读写使用同一套可见性规则，隐藏回收对象及回收合集的内容。应用打开数据库时自动升级结构：旧条目副标题默认为空，旧资料保持正常状态。 |
| [回收站](../src/trash.rs) | 普通删除只更新目标的回收状态，保留关系与文件。独立的 Web 入口恢复或预览、确认永久删除；确认绑定本次移入记录及影响范围，事务内重新验证，提交后清理附件。 |
| [MCP 监听](../src/mcp/mod.rs)、[工具](../src/mcp/tools.rs) | `rmcp` 提供无会话的 Streamable HTTP。HTTP 层校验回环 Host、Origin 与令牌，工具根据令牌权限发现与执行。版本校验、删除预览以及原件流式传输共享同一份资料库；确认凭据和传输票据仅保存在进程内。 |
| [附件](../src/attachments.rs) | 上传字节先落临时文件；校验预览类型，使用独立存储键而不是用户文件名。分别提供下载、按需预览及封面选择。物理清理保留仍被分享快照引用的原件。 |
| [整库分享](../src/share/mod.rs) | Web 和 MCP 共用持久任务和分片上传。单工作者执行导出、校验和入库；独立只读连接查询进度。导出同时捕获可见资料和原件引用，最多并行打开八份原件，按清单顺序流式写入快速 Deflate 压缩的 ZIP。导入先按版本化 ZIP 清单校验暂存原件，确认后在一个 SQLite 事务中提交关系、收据和成功状态。[Web 任务面板](../frontend/src/Share.tsx)复用详情抽屉和本机文件选择；下载由 HTTP 提供 Range。 |
| [GitHub](../src/github.rs) | 从已保存链接生成仓库标识，后台查公开 API。持久缓存和重试时间在 SQLite，读写条目不等网络。 |
| [React 应用](../frontend/src/App.tsx) | 按合集分组的侧栏决定搜索范围；侧栏管理操作按所在合集或列表定址，不依赖当前视图。卡片简介和常规卡片作者的显隐只保留在页面状态里；卡片与编辑器仍使用同一 HTTP 服务。工作区为列表视图工具保留独立的侧边空间，窄屏打开导航时暂时隐藏工具栏。条目详情按打开时的结果 ID 顺序切换，在单个弹层中并列展示封面与独立滚动的详情正文，窄屏上下堆叠；编辑器正文在标题和保存操作之间滚动。[附件查看器](../frontend/src/Attachments.tsx) 只为当前点开的文件挂载。Astryx 提供应用框架和基础控件；[侧栏分隔条](../frontend/src/LibrarySidebar.tsx)、[合集导航、搜索与视图工具](../frontend/src/CatalogControls.tsx)及[详情面板](../frontend/src/ui.tsx)适配了项目内的 Motion UI 组件。[回收站视图](../frontend/src/Trash.tsx)复用同一工作区、搜索和确认面板。 |
| [卡片瀑布流](../frontend/src/MasonryGallery.tsx) | CSS 按结果容器宽度决定卡片宽度，单列可放宽。布局观察容器宽度和卡片高度，从阅读起始边按条目源顺序依次排入最短列；封面加载或容器尺寸改变后就地重排，不重新挂载附件或改变键盘顺序。 |

## 运行边界

从项目根目录启动。默认数据目录是 `data/`，内含 `library.sqlite3`、`attachments/`、分享任务的 `share/` 暂存目录和实例锁；用 `PERSONAL_DATABASE_DATA_DIR` 更换。文件与 SQLite 共同构成可恢复的数据，停服后备份整个目录。`PERSONAL_DATABASE_ADDR` 的默认值为 `127.0.0.1:4318`。仅开发模式用 Vite 代理 Web API；生产构建由 Rust 服务返回。MCP 默认禁用，仅在 `PERSONAL_DATABASE_MCP_ADDR` 指定回环地址且配置令牌时启动，不经由 Web 地址或 Vite 转发。无远端后端、用户账户或私有仓库令牌；MCP 令牌不保护 Web API。

## 当前规格

- [资料组织、展示、附件与仓库状态](specs/personal-library.md)
- [MCP 接入、读写与删除契约](specs/mcp.md)
- [整库 ZIP 分享、后台任务和续传](specs/library-share.md)
- [构建与启动](../README.md) · [开发、验证与备份](development.md)
