# Execution tasks

- [x] 1.1 建立持久化资料库和 HTTP 入口，实现合集/列表/条目、独立标签与全库作者。
  - Design: [数据与接口](implement.md)
  - Acceptance: [场景 A、B](specs/library.md) 通过；跨合集写入不部分生效，删除列表不丢条目。

- [x] 1.2 实现附件本地存取、预览允许列表及单一封面约束。
  - Dependencies: 1.1
  - Acceptance: [场景 D](specs/library.md) 的原件下载、封面归属和预览类型边界通过。

- [x] 1.3 实现公开 GitHub 仓库识别、后台取数、缓存和失败处理。
  - Dependencies: 1.1
  - Acceptance: [场景 E](specs/library.md) 的去重、日期来源及缓存/失败行为可验证。

- [x] 2.1 实现同风格的中文界面，侧栏、组织/编辑、全库作者和混排卡片接入真实 API。
  - Design: [HTTP 对接契约](implement.md)
  - Acceptance: 从空库可在界面完成 [场景 A、B、C](specs/library.md)，可看到仓库指标或其真实状态。

- [x] 2.2 实现上传、封面选择、点击预览与仅下载回退。
  - Dependencies: 1.2, 2.1
  - Acceptance: 用浏览器验证 [场景 D](specs/library.md)：不预载非封面附件，点击后才加载，Office/PSD 等只提供下载。

- [x] 3.1 集成验收并同步现行文档。
  - Dependencies: 1.1, 1.2, 1.3, 2.1, 2.2
  - Acceptance: 独立构建，Rust 测试和浏览器流程有实际证据，重启可继续使用；README 说明启动/配置/限制，当前架构与规格仅陈述交付事实，`doco check personal-library-v1` 通过。

## Verification
- 1.1/1.2/1.3：`cargo fmt --check`、`cargo test --locked`（4 个集成场景）、`cargo clippy --locked --all-targets -- -D warnings` 和 `cargo build --locked` 通过。用真实 SQLite/HTTP 验证了跨合集写入回滚、双语检索、共享作者改名、删除列表保留条目；附件原始字节与范围下载、封面归属/清除、未知文件/Office/PSD 不能内联。可控 GitHub 响应验证保存不阻塞、仓库去重、默认分支日期、失败冷却和缓存保留。
- 重启与联网抽查：在临时数据目录运行真实可执行文件和生产前端。重启后列表、中文标签别名、作者引用、卡片类型、指定封面和二进制附件仍在；PSD 原件逐字节相同，预览接口返回 415。octocat/Hello-World 的主页和文件链接只显示一组指标，star 和默认分支提交时间与 GitHub API 当次结果一致；重启可复用缓存。
- 2.1/2.2：`npm --prefix frontend ci`、`npm --prefix frontend run build` 和 `npm --prefix frontend run test:e2e`（2 个真实浏览器流程）通过。两个流程都从空库开始。验证了多列表、别名隔离、跨合集共享作者、错误提示、卡片等宽和两种封面几何尺寸、长信息不截断。网络请求记录证实：列表、详情和编辑器不会预取非封面附件；点开文本/音频才取内容，关闭或切换会卸载查看器；Office/PSD/未知格式仅下载且原件字节一致。
- 3.1：额外用本机 Chrome 抽查 PDF 与 MP4：点击才将完整 PDF 字节交给浏览器 PDF 查看器；切换到 H.264 视频后成功解码，播放时间推进，关闭即卸载。通过 Chrome 窗口截图和 390 像素窄屏截图检查了侧栏、混排卡片和内容区域。README、当前架构和规格已同步，内部链接有效；运行 `doco check personal-library-v1`。变更保持 active，未执行 complete/archive。
