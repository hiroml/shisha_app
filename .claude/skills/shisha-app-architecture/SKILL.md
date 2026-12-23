---
name: shisha-app-architecture
description: Shisha Cellar（自宅シーシャフレーバー管理アプリ）の技術スタック・データ所有モデル・設計方針。機能追加や設計判断をする前に参照する。
---

# Shisha Cellar アーキテクチャ方針

## 技術スタック
- Rust / Axum / Askamaテンプレート / htmx（SSR + 部分更新、SPAフレームワークは不使用）
- DB: SQLite（sqlx、`migrations/`配下のマイグレーションを起動時に自動適用）
- 画像: サーバーのローカルファイルシステムに保存（DB BLOBやクラウドストレージは不使用）。保存先は `UPLOAD_DIR`（本番`/data/uploads`、ローカル`data/uploads`）で、`/uploads/*` として配信する。`static/`配下はCSS/JS専用でDockerイメージに焼き込まれるため、アップロード画像を置くと再デプロイ時に消える。
- デプロイ: Fly.io（永続ボリューム`shisha_data`を`/data`にマウントし、SQLiteファイルと画像を保持）/ GitHub Actionsでbuild・test・lintとデプロイ。本番: https://shisha-cellar.fly.dev/

## データ所有モデル（重要・一般的なアプリと異なる前提）
- ブランド・フレーバーの「マスタ情報（名前・画像等）」を含めて**全データをユーザーごとに完全に独立管理**する。
- 共有カタログは存在しない。各ユーザーが自分のブランド/フレーバー/残量/評価/メモ/ミックスを持つ。
- 他ユーザーのデータは閲覧専用で見える。閲覧導線はプロフィールページ（ユーザー一覧 → 選択）経由。
- スキーマ設計時は、brands/flavors/mixes等の主要テーブルすべてに owner の user_id を持たせ、書き込み権限は本人のみ、読み取りは認証済み全ユーザーに許可する想定で設計する。

## 画面構成の方針
- フレーバー詳細画面はタブ切替（基本情報／評価・メモ／ミックス）。
- ミックスは独立した一覧画面を持つ（カード形式、使用フレーバーのサムネ表示）。
- 評価は5段階の星評価。
- 残量は3段階（例: 残りわずか/半分程度/十分）で確認・更新。
- 検索はフレーバー名・味の系統（柑橘/果物/トロピカル/香水/お花/清涼感/お菓子）・種類（ダーク/シガー/ブロンド）・フリーワードに対応。
- ライト/ダークモードはCSSカスタムプロパティ + `data-theme`属性切替（`static/js/theme.js`）で実装し、SPA化はしない。

## DBスキーマ（`migrations/0002_domain_schema.sql`）
- `brands` / `flavors` / `mixes` はすべて `owner_user_id` 列を持ち、ユーザーごとに独立（上記のデータ所有モデル通り）。
- `flavors.flavor_kind` は `dark`/`cigar`/`blonde`（ダーク/シガー/ブロンド）のCHECK制約付きenum文字列。
- `flavors.remaining_level` は `0`(残りわずか)/`1`(半分程度)/`2`(十分) の3段階。
- `flavors.rating` と `mixes.rating` は `1`〜`5` の整数（星評価、null許容）。
- 味の系統は `flavor_taste_tags` 中間テーブルで多対多（`citrus/fruit/tropical/perfume/floral/minty/sweet`）。
- ミックスとフレーバーの関連は `mix_flavors` 中間テーブル。`ratio_percent`（配合割合%、任意）を持つ。合計100%かの検証はアプリ層。
- 新しいテーブル/列を追加するときも `owner_user_id` を持たせ、書き込みはowner本人のみに制限する前提を崩さないこと。

## 認証（実装済み）
- パスワードハッシュ: `argon2`（`src/auth.rs` の `hash_password`/`verify_password`）。
- セッション: `tower-sessions`(0.12系) + `tower-sessions-sqlx-store`(0.13、sqliteフィーチャ)。同じSQLiteプールにセッションテーブルを自動マイグレーション（`SqliteStore::migrate()`）。tower-sessionsとtower-sessions-sqlx-storeはバージョンの組み合わせに注意（core crateのバージョンが一致しないと`SessionStore`トレイトの不一致でコンパイルエラーになる。現状は`tower-sessions = "0.12"` + `tower-sessions-sqlx-store = "0.13"`で解決）。
- Cookieの`Secure`属性は環境変数`COOKIE_SECURE`で制御（本番fly.tomlで`true`、ローカル`.env.example`で`false`）。HTTPS配信でないとブラウザがCookieを送らないため。
- ログイン状態は `CurrentUser`（`src/auth.rs`）というAxum extractorで取得する。ハンドラ引数に`current_user: CurrentUser`を追加するだけで未ログイン時に自動で`/login`へリダイレクトされる。
- **ユーザー登録はオープン登録**（誰でも`/register`から作成可能、招待制ではない）。
- ルート: `GET/POST /register`, `GET/POST /login`, `POST /logout`（`src/routes/auth.rs`）。
- CSRF対策やレート制限は未実装（現状のスコープ外、必要になったら追加検討）。

## 画面実装（実装済み）
- ルート構成: `src/routes/{brands,flavors,mixes,users}.rs`。それぞれ一覧/新規作成/詳細のハンドラを持つ。
- **他ユーザー閲覧パターン**: 一覧系ハンドラ（`/brands`, `/flavors`, `/mixes`）はクエリパラメータ `user_id` を受け取り、`target_user_id = user_id.unwrap_or(current_user.id)` でどのユーザーのデータを表示するか決める。詳細系ハンドラ（`/brands/:id`, `/flavors/:id`, `/mixes/:id`）はレコードの`owner_user_id`と`current_user.id`を比較して`is_owner`を算出する。
- `is_owner`がfalseのときはテンプレート側で編集フォーム（追加ボタン、残量/評価更新フォーム、メモ編集）を隠し、代わりに読み取り専用のテキスト表示にする。書き込み系POSTエンドポイント（`/flavors/:id/remaining`等）は`ensure_owner`ヘルパーでサーバー側も必ずチェックする（UIを隠すだけでなく二重に防御する）。
- 新しい画面でも他ユーザー閲覧に対応する場合は、このパターン（一覧=`user_id`クエリ、詳細=`is_owner`フラグ）を踏襲すること。
- プロフィール導線: `/users` → `/users/:id` → `/brands?user_id=X` 等。

## 詳細は
要件の全文は `docs/requirements.md` を参照。開発・デプロイ手順は `.claude/skills/shisha-app-workflow/SKILL.md` を参照。
