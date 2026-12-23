---
name: shisha-app-workflow
description: Shisha Cellarプロジェクトでの開発・マイグレーション・デプロイの進め方。ローカル実行、DBマイグレーション追加、Fly.ioデプロイ、Git運用のやり方を確認するときに使う。
---

# Shisha Cellar 開発ワークフロー

## ローカル実行
```
cp .env.example .env
cargo run
```
起動時に `migrations/` 配下の未適用マイグレーションが `sqlx::migrate!` により自動実行される（`src/db.rs` 参照）。`http://localhost:3000` で確認。

## マイグレーションの追加
`sqlx-cli` を使う場合: `sqlx migrate add <name>` で `migrations/` に新しいSQLファイルが追加される。手動で追加する場合は既存ファイルの連番規則（`0001_init.sql` のように4桁連番+スネークケース）に合わせる。

## ビルド・テスト・Lint
```
cargo build
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```
GitHub Actions の `.github/workflows/ci.yml` で同じチェックが `main` へのpush・PR時に走る。

## デプロイ
`main` ブランチへのpushをトリガーに `.github/workflows/deploy.yml` が `flyctl deploy --remote-only` を実行する。リポジトリのSecretsに `FLY_API_TOKEN` の登録が必要。Fly.io側では `fly.toml` の `[[mounts]]` で定義した永続ボリュームにSQLiteファイルと画像を保存する。

## Git運用
- Gitホスティングは GitHub。
- 破壊的操作（force push、reset --hard等）は明示的な指示がない限り行わない。
- コミットは意味のある単位でまとめる。

## 複数ファイル変更時の方針
- 独立して書けるファイル群（スキャフォールド、設定ファイル等）はファイル単位でサブエージェントを並列実行して作成・編集する。内容が決まっている場合は各エージェントへ正確な内容を直接指示し、表記ゆれを防ぐ。
- ファイル間で強い依存関係がある変更（同じロジックを複数ファイルにまたがって一貫させる必要がある場合等）は、依頼者（メインエージェント）が内容を先に確定させてから各ファイルへの書き込みを並列化する。
- 既知の制約: このプロジェクトの環境では `subagent_type: fork` を1メッセージ内で多重に並列起動すると、2件目以降が `Fork is not available inside a forked worker` エラーになることを確認済み。ファイル単位で本当に並列実行したい場合は `general-purpose` など fork以外のagentTypeを使うか、forkは1回ずつ直列で呼び出すこと。詳細は `.claude/skills/shisha-app-architecture/SKILL.md` も参照。
