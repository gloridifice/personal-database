# Implementation design

## 1. Baseline and goals
项目初始为空，无既有接口、迁移或用户数据。[场景 A–E](specs/library.md) 定义目标。只读参考相邻 game-database 项目 frontend/src 下的 main.tsx、App.tsx、styles.css、catalog.css 及其 vendored 主题。不复制游戏业务，不跨目录引用源码、node_modules 或数据。

## 2. Overall approach
从根目录构建 Cargo 可执行文件 `personal-database`；Axum 在 `127.0.0.1:4318` 提供 /api 和 frontend/dist。`PERSONAL_DATABASE_DATA_DIR` 指定 SQLite 与附件目录，默认 data/；支持 `PERSONAL_DATABASE_ADDR`。Vite/React/TS 中文界面使用同款 Astryx/Neutral 风格；如使用相邻项目的 vendored 库，复制到本仓库并保留许可证。Vite 代理 /api。界面不模拟数据；服务端负责持久化和约束。后端分资料存储、附件及 GitHub 元数据；前端区分导航、条目编辑、卡片、按需预览。

## 3. APIs and data model
前后端以此表独立对接。JSON 使用 snake_case；ID 除作者为字符串外均为整数。未知资源 404，非法输入/归属 4xx，唯一 ID 冲突 409。统一 `{error:string}`；删除成功 204。

| 接口 | 输入 / 输出 |
| --- | --- |
| GET /api/navigation | `{collections:[{id,name,lists:[{id,name}]}]}`；包括空合集 |
| POST /api/collections、PUT/DELETE /api/collections/{id} | 创建/更新 `{name}` → `{id,name}`，界面删除须确认 |
| POST /api/collections/{cid}/lists、PUT/DELETE /api/lists/{id} | 创建/更新 `{name}` → `{id,name}` |
| GET/POST /api/collections/{cid}/tags、PUT/DELETE /api/tags/{id} | GET 返回数组；写 `{name,aliases:[{locale,value}]}` → `{id,name,aliases}` |
| GET/POST /api/authors、PUT/DELETE /api/authors/{id} | GET 返回全库作者数组；建 `{id,name,url}`、改 `{name,url}` → `{id,name,url}`；被引用作者不可删除（409） |
| GET /api/collections/{cid}/entries?q=...&list_id=...、POST 同地址无查询串 | GET 返回 Entry 数组，两项过滤可选且可叠加；POST 写 EntryInput → Entry |
| GET/PUT/DELETE /api/entries/{id} | 读、用完整 EntryInput 更新（不动附件封面）、删除；读写返回 Entry |
| POST /api/entries/{id}/attachments?name=... | URL 编码原名、每次一个文件的原始字节 → Attachment |
| GET /api/attachments/{id}/download、GET /api/attachments/{id}/preview、DELETE /api/attachments/{id} | 原件下载、支持的预览（不支持 415）、删除 |
| PUT /api/entries/{id}/cover | `{attachment_id:整数或null}` → Entry |

`EntryInput = {title,description,card_type,links:string[],author_ids:string[],list_ids:number[],tag_ids:number[]}`；创建缺省数组/简介为空，`card_type` 默认 `regular`，另可为 `illustration`。`Entry` 额外含 `id,collection_id,attachments:Attachment[],cover_attachment_id:number|null,github:Repo[]`。`Attachment = {id,name,size,preview_kind}`，类型为 `image | audio | video | pdf | text | null`。`Repo = {owner,repo,stars:number|null,last_commit_at:string|null,status}`，状态为 `pending | ready | stale | unavailable`。界面用全库作者字典解析 ID。

## 4. Algorithms and rules
- SQLite 开外键。复合外键或事务校验保证列表/标签与条目同合集，条目修改及关系替换原子提交。作者 ID 小写 ASCII snake_case，如 `hayao_miyazaki`；显示名独立。搜索先限定合集及可选列表，再以绑定参数匹配文本、标签或别名，避免条目重复。
- 附件元数据含归属、原名、媒体类型、大小和内部存储键；原名不作路径。附件写失败清理临时文件。对可内联的类型用允许列表，防止任意 HTML 等同源执行。无活动附件时不创建查看器/加载字节，关闭或换条目时清空；只有卡片指定封面允许独立显示。
- 仅 HTTP(S) 数据链接；从合法 github.com 仓库路径去 `.git` 和后续路径，大小写无关去重。后台仅访问固定 API：先取仓库，按其默认分支取 HEAD 的提交者日期。持久缓存成功数据 24 h；请求设超时、有限并发、失败冷却，保留旧成功数据。保存不等网络，新条目及重启/回访的过期仓库能自动更新，UI 可轮询重新读取。

## 5. Fixed decisions and discretion
条目不跨合集；卡片类型按条目；附件只有点击才预览，Office/PSD 仅下载。栈、API、独立运行及用户行为已定，无阻塞产品问题；SQL 库、内部模块、UI 组件拆分与等效调度实现可自行选择。不引入第三方文件转换或私有 GitHub 认证。

## 6. Verification and documentation impact
运行 Rust 格式检查/测试、前端安装/类型检查/生产构建，用隔离数据目录和真实浏览器验收场景 C/D（含预览请求发生时机）。验证 A/B 的错误原子性；E 用可控响应检验真实字段映射与故障处理而非假定在线 star 数。记录实际命令和未运行限制。同步根目录 README.md、doco/architecture.md 及适用的当前规格；本变更保留 active，不自动 complete/archive。
