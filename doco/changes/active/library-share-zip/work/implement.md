# 实现设计

## Baseline and goals

干净的 `e6fb1a0` 工作区。`App` 同时供 Web 和可选 MCP 使用。`Store` 用单连接 SQLite 写池，活跃视图排除回收对象；原件用随机存储键，永久删除后清理文件。现有附件 MCP 票据不支持续传，保持原状。目标见[分享契约](specs/library-share.md)。

## Overall approach

[分享模块](../../../../../src/share/)分离 ZIP、数据快照/入库、任务与 HTTP 路由。SQLite v4 在同一库保存任务、导出快照及附件引用、成功导入 ZIP 的 SHA-256。单后台工作者处理待执行和重启前未完成的阶段；独立只读连接查询任务，避免插入事务挡住进度查询。任务使用 UUID；状态依次为 `queued_export` → `exporting` → `completed`，或 `uploading` → `queued_validation` → `validating` → `awaiting_confirmation` → `queued_import` → `importing` → `completed`。有 `duplicate`、`failed`、`expired` 终态。进度以当前阶段的字节数或对象计数表示；重启可重置正在重做阶段的进度。

## Algorithms and rules

导出在一个事务捕获清单和原件键并持久化。原件键被引用期间不物理删除；导出不阻塞条目编辑或回收，后续内容不混入快照。最多并行打开八份原件；写入器仍按清单顺序、流式写入快速 Deflate 压缩的 ZIP（支持 ZIP64，使用 `rawzip` 和 `flate2`）。旧版 Stored 包仍可导入，已发布包不重新压缩。只保留完整 ZIP，写完并落盘再发布。终态释放快照引用，原件只在正常附件记录和导出引用都不存在时清理。

导入分片完整接收后才写入，文件同步后才保存偏移；重做时以数据库偏移截断未确认尾部。校验 SHA-256 后流式遍历 ZIP 目录，拒绝重复名称、非普通文件、未声明文件及越界/重叠区段；总量、读取量均受上限约束。按数字附件 ID 写临时目录，附加校验沿用现有预览类型判断。真实类型与封面引用不合则拒绝。校验产物可跨重启继续用。

导入计划使用现有合集名和全局作者目录，按原 ID 顺序稳定递增后缀。预览标识绑定完整计划；落库事务重算，计划变化则保留已校验 ZIP 和新预览。入库复用已有写入校验及 GitHub 链接投影。原件先以新随机键安装（硬链接，不支持则流式复制），保持暂存原件到提交后；SQLite 原子提交关系、收据和成功状态。回滚或重启回收无引用原件。失效文件、失败产物及历史由后台清理，收据不随历史删除。数据目录的 share 子目录仅生成内部路径。

## APIs and data model

Web 路由：

```text
GET  /api/share/tasks
POST /api/share/exports
POST /api/share/imports
GET  /api/share/tasks/{id}
PUT  /api/share/imports/{id}/upload
POST /api/share/imports/{id}/confirm
GET  /api/share/exports/{id}/download
```

创建导入提交 `{name,size,sha256}`，确认提交 `{preview_id}`；成功操作返回任务。下载由 HTTP 文件服务支持 Range。

- MCP 工具为 `start_library_import`、`get_library_import`、`confirm_library_import`，另有认证的 PUT 分片上传路由。工具返回任务和分片描述；任务按 Web、MCP 写、MCP 删除来源区分，MCP 不可跨范围访问任务，原回环 Host/Origin/令牌校验适用。
- 不符的偏移、任务阶段或过期预览返回冲突；超限与错误体用现有错误格式。服务不主动获取远端的附件或 ZIP。无公网能力。
- Web 保留 Astryx 框架，复用 Motion UI `Panel` 的 drawer，使用可访问本地文件选择器、逐片 SHA-256 和原生下载；进度轮询无需持久长连接。

## Fixed decisions and discretion

ZIP 范围、保留期、续传偏移、确认、授权和原子性为固定约束；模块内命名、UI 文案和进度展示样式可调整。

## Verification and documentation impact

覆盖[场景 A–D](specs/library-share.md#验收场景)，包括真实进程重启、HTTP Range、授权分片和浏览器操作。同步当前规格；执行阶段不 complete 或 archive。