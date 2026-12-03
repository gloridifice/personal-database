# 执行任务

- [x] 1.1 实现 ZIP 格式、快照和安全原子入库
  - Design: [实现设计](implement.md)
  - Acceptance: [完整分享](specs/library-share.md#a-完整分享不暴露回收站)和[冲突、坏包与重复包](specs/library-share.md#c-冲突坏包与重复包)。
- [x] 1.2 实现后台任务、恢复、Web HTTP、MCP 及分片传输
  - Dependencies: 1.1
  - Acceptance: [续传、确认、重启](specs/library-share.md#b-续传确认重启)及[入口与权限](specs/library-share.md#d-入口与权限)的传输与授权。
- [x] 2.1 添加 Web 整库分享任务面板
  - Dependencies: 1.2
  - Acceptance: [入口与权限](specs/library-share.md#d-入口与权限)的 Web 流程可操作，含键盘与减少动态效果。
- [x] 3.1 综合验证，同步当前文档并部署
  - Dependencies: 1.1, 1.2, 2.1
  - Acceptance: 记录 Rust、MCP、浏览器、构建和本地部署验证；更新当前架构和规格，不归档。

## Verification
- Rust：`cargo fmt --check`、`cargo test --locked`（12 项）、`cargo clippy --locked --all-targets -- -D warnings`、`cargo build --release --locked` 通过。覆盖 Web 导出到 MCP 导入、权限和错误偏移、跨重启续传与预览、预览失效、覆盖图片与原件、坏包和重复包，以及崩溃中断入库后仅提交一次。
- 独立临时库冒烟：打包大附件时终止进程，重启后保持原快照和原件字节；到期下载返回 410，临时 ZIP 被清理。
- 浏览器：`npm --prefix frontend run build`、`npm --prefix frontend run test:e2e -- --workers=3`（15 项）通过。测试覆盖键盘打开和回焦、浏览器下载、刷新后按持久偏移续传、拒绝错误文件、确认和直接上传。用 cutty 查看临时库任务抽屉，同时核对上传进度、待确认预览与下载入口。
- 已更新当前架构、分享及 MCP 规格、运行说明和 MCP 客户端技能。已部署到本机 4318，验证 HTTP 首页、四个构建资源和任务接口，重启前后的资料导航一致；先备份了旧程序、入口和 SQLite。变更保持 active。
- 并行导出复测：同盘、相同 48 个原件的两份临时副本（导出 80.62 MiB），串行 37.209 秒、八路并行打开 19.698 秒；逐个原件和整包 SHA-256 一致。完整临时副本（337 个附件，663.88 MiB）用 111.5 秒。Rust 全部测试、Clippy 和 release 构建通过；更新本机后端后核对现有 ZIP 的 Range、ETag、首页及导航均未变化。
- 默认快速 Deflate：Rust 12 项测试、Clippy、release 构建和浏览器分享流程通过；旧 Stored 包仍能导入。同盘 48 个原件的同一份临时库在首次打开后对比：Stored 80.62 MiB（0.19 秒），Deflate 48.24 MiB（0.51 秒），清单和全部原件字节一致。已部署，首页、资料导航和旧 ZIP 续传未变化。
