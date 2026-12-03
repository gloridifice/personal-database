# 本地 MCP 契约

MCP 与 Web 共用资料和附件，沿用[资料库契约](personal-library.md)中的关系、搜索、预览类型和 GitHub 行为，不另建数据目录。客户端操作流程见[英文技能](../../skills/personal-database-mcp/SKILL.md)。

## 启用与权限

- `PERSONAL_DATABASE_MCP_ADDR` 不设置时禁用。设为 `127.0.0.1:4319` 等回环地址时，在独立监听器的 `/mcp` 提供无会话 Streamable HTTP，不提供旧版 SSE 入口、stdio 或公网接入。没有服务端推送；客户端需支持 JSON 结果和每次请求的 Bearer 认证。端口为 `0` 时以启动日志为准。
- 启用时至少配置一个令牌。各令牌须不同，接受 32–256 个 Bearer 令牌字符（ASCII 字母、数字与 `-._~+/=`）。推荐随机生成 32 字节并转为十六进制；重启服务以更换令牌。每个范围仅配置一个令牌，不使用 OAuth 或用户账户。

| 环境变量 | 授权 |
| --- | --- |
| `PERSONAL_DATABASE_MCP_READ_TOKEN` | 发现、查询及下载 |
| `PERSONAL_DATABASE_MCP_WRITE_TOKEN` | 上述操作，以及创建、修改和上传 |
| `PERSONAL_DATABASE_MCP_DELETE_TOKEN` | 上述操作，以及预览和执行移入回收站或直接删除 |

无权限的工具不出现在 `tools/list`，直接调用也拒绝。MCP 和传输入口只接受绑定地址或同端口 `localhost` 的 Host，不接受带 `Origin` 的请求。Web API 不受 MCP 令牌保护；这不是对可直接访问 Web API 或数据目录的本机进程的隔离边界。

## 读取与写入

- `tools/list` 返回当前令牌可调用的参数 schema。成功和业务失败均返回结构化内容；业务失败带 `isError`、`code` 和 `message`。协议错误或 HTTP 鉴权错误不属于业务结果。
- `search_entries` 需要 `collection_id`，可指定 `list_id`、`q` 和 `limit`。默认每页 25 条，最多 100 条，按条目 ID 正序。以返回的 `next_after_id` 作为同一组过滤条件的下一页 `after_id`；`null` 表示本次读取无下一页。翻页不锁定跨请求快照。
- 查询、创建或更新单个合集、列表、条目、标签或作者时，返回 `item` 及其 `version`。更新和设置、清除封面要求 `if_version` 与事务中的对象快照一致；否则返回 `conflict`。这是内容快照标识，不是修订次数。条目的标识包含附件与封面，不受 GitHub 缓存刷新影响。Web API 保持原有的更新契约。
- `update_entry.patch` 省略字段则保留原值；`[]` 清空相应关联或链接，`""` 可清空副标题或简介。补丁不接受 `null`。标签更新提交完整的别名列表，作者更新提交完整的名称和链接。不支持将条目、标签或列表移动到另一个合集。
- `preview_delete` 返回目标、`action`、各类影响的数量及每类最多 20 个 ID 样本；回收站条目造成的影响只给数量，不提供 ID。`action` 为 `move_to_trash` 时，合集、列表或条目只移入 Web 回收站，不删除记录或文件；标签、作者和附件仍为 `permanent`。已被引用的作者（含回收站条目的引用）返回 `blocked`，不发确认凭据。可执行时发放 5 分钟、一次性的确认凭据。`delete_object` 在同一事务中重新核对目标和受影响的 ID；变化后需要重新预览。确认凭据不代替客户端的人类确认。
- MCP 不提供回收站列举、恢复或永久删除工具。普通导航、查询、编辑和附件操作不接受回收的对象，也不返回回收列表的成员关系。回收站只能通过 Web 操作。

## 附件传输

- 附件名称仅作标签，不作为路径使用。`upload_attachment` 和 `read_attachment` 用标准 Base64 传输最多 256 KiB 解码后的原件字节。`list_attachments` 不读取文件内容。上传后的预览和封面校验与 Web 相同。
- `prepare_attachment_upload` 需要 `entry_id`、`name` 和准确的 `size`（最多 1 GiB），`prepare_attachment_download` 需要附件 ID。票据有效 5 分钟，仅限原令牌、原方向，使用一次即消耗。兑换时重新检查条目是否可访问；条目或合集在回收站时，即使持有此前签发的票据也不能传输。确认凭据和传输票据在重启后失效。
- 使用返回的 `method` 和 `path` 在 MCP 地址上发起普通 HTTP 请求，携带同一个 Bearer 令牌和由 `ticket_header` 指定的票据头。`PUT` 发送原始字节，字节数不匹配不提交；成功返回 `201` 与附件元数据。`GET` 返回原件，不支持 `Range`。服务不接受任意服务器路径或 URL 作为附件来源。

## 整库分享包导入

- `start_library_import` 接受 `{name,size,sha256}`；`get_library_import` 接受 `{task_id}`。两者返回 `task` 和上传阶段的 `upload` 描述。只有写或删除范围可发现和执行这些工具，以及 `confirm_library_import`。MCP 只见同令牌范围创建的导入任务，不导出、不跨范围访问任务；Web 本机任务面板可管理共用队列。
- 用同一 MCP 地址和对应范围的 Bearer 认证，按 `upload.method` 和 `upload.path` PUT 原始 ZIP 分片；不使用附件的一次性票据。请求带 `Content-Range`，成功返回包含 `uploaded_bytes` 的任务。重启后重新查询并从该偏移续传。不能把路径、URL 或 Base64 ZIP 交给工具。
- 在 `task.status` 为 `awaiting_confirmation` 时，给用户看 `task.preview` 的数量和冲突处理，再用 `{task_id,preview_id}` 调用 `confirm_library_import`。轮询同一 ID 直到完成、失败或要求重新预览；同包已提交时状态为 `duplicate`。格式、保留期、去重和错误处理遵循[整库分享契约](library-share.md)。
