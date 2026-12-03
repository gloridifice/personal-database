<div align="center">

<img src="../frontend/public/library.svg" alt="Personal Database のアイコン" width="64">

# Personal Database

</div>

<div align="center">

[English](../README.md) | [简体中文](zh-CN.md) | 日本語 | [Français](fr-FR.md)

</div>

記事、リンク、イラスト、ファイルをコレクションやリストに整理する、ローカルで動作する単一ユーザー向けの Web アプリです。画面表示は簡体字中国語です。

<p align="center">
  <img src="images/cover.jpg" alt="ソフトウェアの一覧をカードで表示する Personal Database">
</p>

## クイックスタート

### エージェントにセットアップを任せる

<details>
<summary>セットアップ用のプロンプトを表示</summary>

この端末でコマンドを実行できるコーディングエージェントに、次のプロンプトを貼り付けてください。

```text
この端末に https://github.com/gloridifice/game-assets-database.git をセットアップしてください。

作業を始める前に、次の点を確認してください。
1. データベースと添付ファイルをどこに保存しますか？フォルダーまたはドライブを指定できます。（既定：ホームディレクトリ内の game-assets-database/）
2. 端末の起動時にサービスを自動起動しますか？（既定：いいえ）
3. インポートする既存のデータベースはありますか？ある場合は、元のデータディレクトリのパスを尋ねてください。（既定：なし）
4. MCP を有効にしますか？どの権限を許可しますか？（既定：有効。読み取り・書き込み・削除を許可）

番号ごとの回答か「既定の設定で」という返事を待ってから、リポジトリの手順に沿ってビルドと設定を行ってください。サービスにはこの端末からだけアクセスできるようにし、既存のデータは上書きしないでください。完了したらアクセス先の URL とデータディレクトリを教えてください。MCP トークンはチャットに貼らないでください。
```

</details>

### インストール

安定版の Rust と Node.js 24（npm を含む）を用意し、リポジトリのルートで実行します。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked
```

<http://127.0.0.1:4318/> を開きます。サーバーを停止するには `Ctrl+C` を押します。Web アプリにアカウント認証はないため、インターネットには公開しないでください。

### 更新

サーバーを停止し、添付ファイルを含むデータディレクトリ全体（既定は `data/`）をバックアップします。コードを更新するときはこのディレクトリを残し、インストール時のコマンドをもう一度実行します。

## 機能

- 同じ項目をコレクション内の複数のリストに登録でき、著者情報はコレクション間で共有できます。タイトル、概要、タグ、多言語のタグ別名で検索できます。
- 通常カードとイラスト用カードをメイソンリー表示で閲覧し、検索結果の項目を順に切り替えながらカバー画像と詳細を確認できます。
- 対応する添付ファイルを必要なときにプレビューし、画像をカバーに設定したり、元のファイルをダウンロードしたりできます。
- リンクした公開 GitHub リポジトリのスター数と、デフォルトブランチの最新コミットを表示します。
- ごみ箱からコレクション、リスト、項目を復元できます。完全に削除する前には影響範囲を確認できます。
- ローカルの MCP クライアントから、読み取り・書き込み・削除の権限に応じて同じライブラリを利用できます。

## ソースからのビルド

同じ環境でフロントエンドをビルドした後、Rust サーバーをリリースビルドします。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo build --locked --release
```

サーバーが `frontend/dist/` を参照できるように、リポジトリのルートから実行してください。

## ライセンス

プロジェクト全体に適用されるライセンスは掲載されていません。同梱コンポーネントについては、[Astryx の告知](../frontend/vendor/astryx/THIRD_PARTY_NOTICES)と [Motion UI の告知](../frontend/vendor/motion-ui/NOTICE)を参照してください。

## 開発

- [開発・テスト・ローカルデータ](../doco/development.md)
- [アーキテクチャ](../doco/architecture.md)と[ライブラリの仕様](../doco/specs/personal-library.md)
- [MCP の設定と権限](../doco/specs/mcp.md)、[MCP クライアントの操作手順](../skills/personal-database-mcp/SKILL.md)
