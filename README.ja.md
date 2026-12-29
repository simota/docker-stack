# Docker Stack: Linux / macOS 向けネイティブ Docker GUI

[English](README.md) | 日本語

Docker Stack は、Docker のコンテナ、イメージ、ボリューム、ネットワーク、Docker Compose プロジェクトを管理するオープンソースのデスクトップアプリです。Rust 製で、画面は Electron や WebView ではなくネイティブウィンドウに直接描画します。Linux や macOS で動いている Docker Engine に接続して使います。表示は日本語と英語に対応しています。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/containers-dark.webp">
  <img src="docs/images/containers-light.webp" width="1240" alt="Docker Stack のコンテナ一覧。単体のコンテナ、Docker Compose のスタック、CPU・メモリ・ディスクのメーターが並ぶ">
</picture>

スクリーンショットはサンプルデータです。

## 主な機能

- **コンテナ管理**: 起動、停止、再起動、一時停止、強制終了、削除。ログの追跡、exec によるターミナル、CPU とメモリの表示
- **Docker Compose**: スタック単位の up、start、restart、stop、pull、down、down 済みスタックの再起動と、サービス・ポート・ネットワークの構成図
- **イメージの更新**: 新しいイメージの有無を確認し、単体のコンテナは設定を保ったまま更新
- **作成と複製**: イメージからフォームでコンテナを作成。既存コンテナの設定を引き継いだ複製
- **ディスクの整理**: 停止中のコンテナ、未使用のネットワーク、イメージ、ボリューム、ビルドキャッシュをまとめて削除
- **異常の通知**: 0 以外の終了コード、メモリ不足による強制終了、ヘルスチェックの失敗
- **Docker コンテキスト**: ローカル、rootless、TCP のデーモンを切り替え

## Docker Desktop の代わりになるか

コンテナ、イメージ、ボリューム、ネットワーク、Compose の管理画面としては置き換えられます。Docker Engine や仮想マシンは含まないため、動作中の Docker デーモンが別途必要です。SSH コンテキスト、Kubernetes、Windows には対応していません。

## インストール

[リリースページ](https://github.com/simota/docker-stack/releases)で、Linux x86_64 用と macOS(Apple シリコン)用のビルド済みバイナリを配布しています。導入手順は[英語版 README](README.md#prebuilt-binaries) にあります。macOS 版は Apple の公証を受けていないため、初回起動時に「システム設定 → プライバシーとセキュリティ → このまま開く」で許可してください。

ソースからビルドする場合は、[Rust](https://rustup.rs) を用意して次を実行します。

```sh
git clone https://github.com/simota/docker-stack.git
cd docker-stack
./scripts/install.sh --deps
```

`--deps` を付けると、ビルドに必要な依存パッケージも入ります(Linux では sudo が必要)。インストール先は、Linux が `~/.local/bin`、macOS が `/Applications` です。

操作方法、キーボードショートカット、設定ファイル、アンインストールの手順は[英語版 README](README.md) にあります。

## ライセンス

[Apache License 2.0](LICENSE)。Docker Stack は独立したプロジェクトで、Docker, Inc. との提携や同社の承認はありません。Docker は Docker, Inc. の商標です。
