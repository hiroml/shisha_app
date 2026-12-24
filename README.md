# Shisha Cellar

自宅のシーシャフレーバー在庫を管理するWebアプリ。Rust (Axum + Askama + htmx) / SQLite / Fly.io。

## セットアップ

```bash
cp .env.example .env
mkdir -p data
cargo run
```

http://localhost:3000 を開く。

## 構成

- `src/` — Axumサーバー本体（ルーティング、DB接続、状態管理）
- `templates/` — Askamaテンプレート（htmxで部分更新）
- `static/` — CSS/JS（ライト/ダークモード切替を含む）
- `migrations/` — sqlxマイグレーション（起動時に自動適用）
- `.github/workflows/` — CI（build/test/lint）とFly.ioへの自動デプロイ

## ドキュメント

- 要件定義・決定事項: [`docs/requirements.md`](docs/requirements.md)
- 開発ワークフロー: `.claude/skills/shisha-app-workflow/SKILL.md`
- アーキテクチャ/設計方針: `.claude/skills/shisha-app-architecture/SKILL.md`
- レビュー結果と改善案: `.claude/skills/shisha-app-review/SKILL.md`
- 有名ブランドの出典とロゴの追加方法: `docs/brand-templates.md`

## デプロイ

`main` ブランチへのpushで `.github/workflows/deploy.yml` がFly.ioへ自動デプロイする。事前に `fly volumes create shisha_data` とGitHub Secretsへの `FLY_API_TOKEN` 登録が必要。
