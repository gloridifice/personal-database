<div align="center">

<img src="frontend/public/library.svg" alt="Personal Database icon" width="64">

# Personal Database

</div>

<div align="center">

English | [简体中文](readme/zh-CN.md) | [日本語](readme/ja-JP.md) | [Français](readme/fr-FR.md)

</div>

A local, single-user web app for organizing articles, links, illustrations, and files into collections and lists. The web interface is in Simplified Chinese.

<p align="center">
  <img src="readme/images/cover.jpg" alt="Personal Database showing a software collection in a card grid">
</p>

## Quick Start

### Let an agent deploy it for you

<details>
<summary>Show deployment prompt</summary>

Copy this prompt into a coding agent that can run commands on your machine:

```text
Deploy https://github.com/gloridifice/game-assets-database.git on this machine.

Before making changes, ask me:
1. Where should the database and attachments be stored? A folder or drive is fine. (Default: game-assets-database/ in my home directory.)
2. Should the service start automatically at boot? (Default: no.)
3. Is there an existing database to import? If so, ask for the path to its data directory. (Default: none.)
4. Should MCP be enabled, and which permissions should it offer? (Default: enabled with read, write, and delete.)

Wait for me to reply with my choices by number or say "use defaults". Then follow the repository's build and setup instructions. Keep the service accessible only on this machine, preserve existing data, and tell me the local URL and data directory when you're done. Don't paste MCP tokens into the chat.
```

</details>

### Install

With stable Rust and Node.js 24 (including npm), run these commands from the repository root:

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked
```

Open <http://127.0.0.1:4318/>. Press `Ctrl+C` to stop the server. The web app has no account authentication; do not expose it to the public internet.

### Update

Stop the server and back up the entire data directory (`data/` by default), including attachments. Keep that directory when updating the checkout, then rerun the install commands.

## Features

- Add entries to multiple lists within a collection, reuse authors across collections, and search by title, description, tag, or multilingual tag alias.
- Browse regular and illustration cards in a masonry grid, or step through covers and details in the current search results.
- Preview supported attachments on demand, choose an image as the cover, and download original files.
- Show star counts and the latest default-branch commit for linked public GitHub repositories.
- Restore removed collections, lists, and entries from the recycle bin, or permanently delete them after reviewing the impact.
- Connect a local MCP client to the same library with read, write, or delete permissions.

## Build from Source

For a release build, use the same prerequisites and build the frontend before the Rust server:

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release
```

Run the server binary from the repository root so it can find `frontend/dist/`.

## License

No project-wide license is included. Vendored components have their own [Astryx notices](frontend/vendor/astryx/THIRD_PARTY_NOTICES) and [Motion UI notice](frontend/vendor/motion-ui/NOTICE).

## Development

- [Development, testing, and local data](doco/development.md)
- [Architecture](doco/architecture.md) and [library behavior](doco/specs/personal-library.md)
- [MCP setup and permissions](doco/specs/mcp.md) and [MCP client workflow](skills/personal-database-mcp/SKILL.md)
