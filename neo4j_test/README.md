# Neo4j とグラフ可視化のローカル検証

書籍の注文を題材に、Light Bringer から Neo4j へ公開し、Neo4j Browser とデスクトップアプリで同じグラフを確認します。サンプルは DDD モードのカード4枚、関係3本、カードの配置4件を含みます。[注文サンプル](order-sample.json)

## Neo4j を起動してサンプルを公開する

macOS でローカルの Docker Desktop を起動し、Docker Compose、Rust、Xcode Command Line Tools、OpenSSL 1.1.1 以降、`jq`、`uuidgen` を用意します。リポジトリのルートで実行します。

```bash
cd neo4j_test
./run.sh
```

スクリプトは Neo4j Community Edition 5.26.33 を起動し、Light Bringer の CLI で公開、照合、DDD 経路検索、JSON 書き出しを行います。成功すると「書籍を注文する → 注文 → 書籍が注文された → 決済を依頼する」と、書き出した JSON のパスが表示されます。再実行すると同じ検証用プロジェクトのリビジョンが進み、JSON は実行ごとのフォルダに保存されます。

Compose プロジェクト名は `light-bringer-neo4j-test` です。待受はローカルの `127.0.0.1` に限り、CLI は HTTPS の `17473`、Browser は HTTP の `17474` と Bolt の `17687` を使います。認証情報、CA、公開先設定、書き出した JSON は `.runtime/` に保存します。[基本の Compose 設定](../docker/neo4j-compose.yml) · [CLI の手順](../docs/neo4j.md)

## Neo4j Browser で表示する

1. [Neo4j Browser](http://localhost:17474/browser/) を開き、接続先が `neo4j://localhost:17687` であることを確認します。ユーザー名に `neo4j` を入力します。次のコマンドでパスワードをコピーし、ログイン画面に貼り付けます。

   ```bash
   cut -d / -f 2- .runtime/auth.txt | tr -d '\n' | pbcopy
   ```

2. データベースに `neo4j` を選びます。スクリプトが表示した `.runtime/runs/…/visualize.cypher` を開き、内容をクエリエディターに貼り付けて実行します。クエリには今回のプロジェクト ID が設定されています。[クエリのひな形](visualize.cypher)
3. 結果の **Graph** を開き、ノード4個が矢印3本でつながることを確認します。ノードの `name` と関係の `event_storming_relation` は、各要素を選ぶとプロパティで確認できます。

## Light Bringer で書き戻したグラフを表示する

別のターミナルでリポジトリのルートからデスクトップアプリを起動します。

```bash
cargo run --locked --manifest-path apps/desktop/Cargo.toml
```

ツールバーの「JSON 取込」で、スクリプトが表示した `from-neo4j.json` を選択し、新規 `.lbproj` の保存先を指定します。DDD モードのカード4枚と矢印3本が表示され、左上のコマンドから右上の集約、右下のドメインイベント、左下のポリシーの順につながることを確認します。元のサンプルから表示を確認する場合は、`order-sample.json` を同じ手順で取り込めます。

## ログを確認する・停止する

`neo4j_test/` で次を実行します。停止後もデータボリュームと `.runtime/` は保持され、`./run.sh` で再開できます。

```bash
./run.sh logs
./run.sh down
```
