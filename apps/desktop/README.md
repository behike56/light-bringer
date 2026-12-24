# Light Bringer デスクトップアプリ

Rust と gpui-kit で実装した macOS アプリです。ドメイン知識をグラフとして編集し、プロジェクトを `.lbproj` に保存します。画面の操作方法は[リポジトリの README](../../README.md)を参照してください。

## ローカルで開発する

Rust の stable ツールチェーンと Xcode Command Line Tools を用意してください。Make のターゲットは `apps/desktop/` とリポジトリのルートの両方で実行できます。以下のファイルパスは `apps/desktop/` からの相対パスです。

### ソースから起動する

```sh
make run
```

デバッグビルドを作成するには `make build` を実行します。

### コードを検証する

stable ツールチェーンに `rustfmt` と `clippy` を追加してください。`make check` は CI のデスクトップジョブと同じ設定で、フォーマット検査、Clippy、テストを実行します。[CI ワークフロー](../../.github/workflows/desktop-verify.yaml)

- `make format` はソースコードを整形します。
- `make format-check` はソースコードを変更せずに整形状態を検査します。
- `make lint` は全ターゲットを Clippy で検査し、警告をエラーとして扱います。
- `make test` は Cargo のテストを実行します。

### macOS のアプリを作成する

Apple Silicon 搭載の Mac で実行します。リポジトリのルートからは `make app` で作成できます。

```sh
make app
open "target/macos/Light Bringer.app"
```

`target/macos/` にアドホック署名済みの `Light Bringer.app` と `light-bringer-macos-arm64.zip` が生成されます。公証と GitHub Release の手順は[macOS 向けの作成・配布手順](../../docs/macos-distribution.md)を参照してください。

## 実装の入口

- 画面と操作の実装は [`src/ui/`](src/ui/) にあります。[デスクトップアプリの設計](../../docs/design/desktop-app.md)
- ノード、関係、配置の定義は [`src/graph.rs`](src/graph.rs) にあります。[DDD モードの設計](../../docs/design/event-storming.md)
- プロジェクトの保存と読み込みは [`src/project.rs`](src/project.rs) と [`src/project/archive.rs`](src/project/archive.rs) にあります。[プロジェクトファイル設計](../../docs/design/project-file.md)
- Neo4j に公開する CLI の実装は [`src/neo4j/`](src/neo4j/) にあります。[Neo4j CLI の手順](../../docs/neo4j.md)
