<div align="center">

<img src="../frontend/public/library.svg" alt="个人资料库图标" width="64">

# 个人资料库

</div>

<div align="center">

[English](../README.md) | 简体中文 | [日本語](ja-JP.md) | [Français](fr-FR.md)

</div>

本地单用户 Web 应用，用合集和列表整理文章、链接、插画和文件。界面为简体中文。

<p align="center">
  <img src="images/cover.jpg" alt="个人资料库以卡片网格展示软件列表">
</p>

## 快速开始

### 让 Agent 帮你部署

<details>
<summary>展开部署提示词</summary>

把下面的提示词复制给能在你电脑上运行命令的编程 Agent：

```text
帮我在本机部署 https://github.com/gloridifice/game-assets-database.git。

先向我确认：
1. 数据库和附件存在哪里？可以指定目录或盘符。（默认：用户主目录下的 game-assets-database/。）
2. 是否开启开机自启？（默认：关闭。）
3. 是否有现成的数据库要导入？如果有，请让我提供原数据目录的路径。（默认：不导入。）
4. 是否启用 MCP？要开放哪些权限？（默认：启用，开放读取、写入和删除权限。）

等我按编号回复，或回复「按默认」，再按仓库文档构建和配置。服务仅允许本机访问，不覆盖已有数据。完成后告诉我访问地址和数据目录，不要在对话中贴出 MCP 令牌。
```

</details>

### 安装

准备 Rust 稳定版和 Node.js 24（含 npm），在仓库根目录运行：

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked
```

打开 <http://127.0.0.1:4318/>，按 `Ctrl+C` 停止服务。Web 应用不提供账户认证，请勿暴露到公网。

### 更新

先停止服务，再备份整个数据目录（默认 `data/`），包括附件。更新代码时保留该目录，然后重新运行安装命令。

## 功能

- 同一条目可加入合集内的多张列表，作者可跨合集复用；支持按标题、简介、标签及多语言标签别名搜索。
- 在瀑布流中混排常规卡片和插画卡片，也可以在当前搜索结果中逐条查看封面和详情。
- 按需预览受支持的附件，选用图片作为封面，或下载原件。
- 显示所链接的公开 GitHub 仓库的 Star 数和默认分支最新提交。
- 从回收站恢复合集、列表和条目，或在查看影响范围后永久删除。
- 本地 MCP 客户端可按读取、写入或删除权限访问同一资料库。

## 从源码构建

使用相同的环境，先构建前端，再构建 Rust 服务端的发布版本：

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release
```

从仓库根目录运行服务端程序，使其可找到 `frontend/dist/`。

## 许可证

本仓库未提供项目级许可证。内置依赖各有声明，参见 [Astryx 声明](../frontend/vendor/astryx/THIRD_PARTY_NOTICES)和 [Motion UI 声明](../frontend/vendor/motion-ui/NOTICE)。

## 开发

- [开发、测试与本地数据](../doco/development.md)
- [架构](../doco/architecture.md)与[资料库契约](../doco/specs/personal-library.md)
- [MCP 配置与权限](../doco/specs/mcp.md)和 [MCP 客户端操作指南](../skills/personal-database-mcp/SKILL.md)
