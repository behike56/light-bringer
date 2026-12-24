# Light Bringer.app の作成と配布

Apple Silicon 搭載の Mac が対象です。ZIP の中にはアイコン付きの `Light Bringer.app` が入ります。配布先に Rust や開発ツールのインストールは不要です。

## 手元で試す

Rust の stable ツールチェーンと Xcode Command Line Tools を用意し、リポジトリのルートで実行します。

```sh
./apps/desktop/macos/package.sh
open "apps/desktop/target/macos/Light Bringer.app"
```

実行すると `apps/desktop/target/macos/` にアプリと `light-bringer-macos-arm64.zip` ができます。バージョンには既定で `Cargo.toml` の値を使います。スクリプトは ZIP を別の場所に展開し、署名の整合性と同梱の CLI の起動を検証します。

この手順で作るアプリはアドホック署名版です。開発元の身元を確認できないため、インターネットから取得したアプリの起動を macOS が制限する場合があります。[Apple のアプリの安全な開き方](https://support.apple.com/ja-jp/102445)

## Developer ID で署名して Apple の公証を受ける

一般配布にはこちらを推奨します。Apple Developer Program の **Developer ID Application** 証明書と対応する秘密鍵をキーチェーンに用意し、`notarytool` と `stapler` を使える環境で実行します。

1. `security find-identity -v -p codesigning` で署名に使う証明書の名前を確認します。
2. 初回は `xcrun notarytool store-credentials "light-bringer"` を実行し、対話形式で公証用の認証情報をキーチェーンに登録します。
3. 下の証明書名とバージョンを実際の値に置き換えます。このコマンドは署名済みアプリを Apple に送信します。

```sh
DEVELOPER_ID_APPLICATION='Developer ID Application: Example (TEAMID)' \
NOTARY_PROFILE='light-bringer' \
APP_VERSION='0.1.0' \
./apps/desktop/macos/package.sh --notarize
```

公証が承認されると、スクリプトはチケットをアプリに添付して ZIP を作り直します。展開後にチケットと Gatekeeper の判定を確認します。成功時の配布ファイルは **`apps/desktop/target/macos-notarized/light-bringer-macos-arm64.zip`** です。失敗した場合は以前の成果物が残ることがあるため、コマンドの成功を確認してから配布してください。

[Apple の公証要件](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) · [公証とチケット添付の手順](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)

## GitHub Release の自動ビルド

[Desktop Release](../.github/workflows/desktop-release.yaml) は新しい `vX.Y.Z` タグの push で起動します。テスト後にタグから先頭の `v` を除いた値をアプリのバージョンに設定し、アドホック署名版の ZIP を GitHub Release に公開します。ローカルで作った公証済み ZIP は自動で取り込まれません。

通常の [CI](../.github/workflows/desktop-verify.yaml) では `--debug` で同じパッケージ処理を検証します。公開は行いません。

## 配布前の動作確認

別の Mac で配布予定の ZIP をダウンロードし、展開したアプリを「アプリケーション」にコピーします。

1. アプリを起動し、「新規」でプロジェクトを作成します。ノードを追加して保存し、アプリを終了します。
2. Finder で保存した `.lbproj` をダブルクリックし、保存内容が表示されることを確認します。
3. 編集中に別の `.lbproj` を開き、未保存の変更について「キャンセル」を選ぶと元の編集を続けられることを確認します。
