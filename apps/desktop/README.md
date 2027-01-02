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

[`tests/unit/`](tests/unit/) の単体テストだけを実行するには、`apps/desktop/` で `cargo +stable test --locked unit_tests::` を実行します。

### macOS のアプリを作成する

Apple Silicon 搭載の Mac で実行します。リポジトリのルートからは `make app` で作成できます。

```sh
make app
open "target/macos/Light Bringer.app"
```

`target/macos/` にアドホック署名済みの `Light Bringer.app` と `light-bringer-macos-arm64.zip` が生成されます。公証と GitHub Release の手順は[macOS 向けの作成・配布手順](../../docs/macos-distribution.md)を参照してください。

## コードの構成

| 場所 | 役割 |
| --- | --- |
| [src/main.rs](src/main.rs) と [src/bootstrap.rs](src/bootstrap.rs) | GPUI と Neo4j CLI の実行入口です。操作に必要なアダプタを組み立てて渡します。 |
| [src/core/](src/core/) | グラフの制約、編集結果、カード整列、公開時のリビジョン判定を計算する関数型コアです。 |
| [src/core/port/](src/core/port/) | プロジェクトの保存・読込、スナップショットの入出力、グラフ公開に必要な操作を Rust の trait で定義します。 |
| [src/application.rs](src/application.rs) と [src/adapters/inbound/](src/adapters/inbound/) | プロジェクト操作の手順、画面イベント、CLI 引数、バックグラウンド処理を扱う命令型シェルです。 |
| [src/adapters/outbound/](src/adapters/outbound/) | `.lbproj`、SQLite、JSON、Neo4j Query API を扱い、ポートを実装します。 |

コアの編集関数はグラフと入力値から次のグラフを返します。UUID の生成、ファイル選択、表示への反映はアダプタ側で行います。新しい外部接続は、用途に沿ったポートを実装し、`bootstrap` で接続します。

画面と利用手順は [デスクトップアプリ設計](../../docs/design/desktop-app.md)、保存形式は [プロジェクトファイル設計](../../docs/design/project-file.md)、公開コマンドは [Neo4j CLI の手順](../../docs/neo4j.md)を参照してください。
