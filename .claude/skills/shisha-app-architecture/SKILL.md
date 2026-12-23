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
- **台帳（ledger）**: 1ユーザーは複数の名前付き台帳（コレクション）を持てる（`ledgers`テーブル、`owner_user_id`）。`brands`/`flavors`/`mixes`は`owner_user_id`に加えて`ledger_id`を持ち、一覧・新規作成は常にどちらか特定の台帳に対してスコープされる。`owner_user_id`は引き続き「この台帳は誰のものか」を一意に決める（1台帳=1ユーザー）ので、詳細画面の`is_owner`判定は従来どおり`owner_user_id`比較のままでよい（台帳をまたいでも変わらない）。
  - 自分のデータを見る/作るときは常にセッションに保存された「現在の台帳」（`src/ledger.rs`の`active_ledger_id`）を使う。他ユーザーを閲覧するときはクエリパラメータ`ledger_id`（省略時はそのユーザーの最初の台帳）を使う。この判定は`ledger::resolve_target_ledger_id()`に集約されている。
  - 台帳の切替は`POST /ledgers/:id/switch`（セッション更新、`redirect_to`フィールドで呼び出し元ページに戻る）。一覧画面には`templates/_ledger_switcher.html`をincludeして切替UIを出す。
  - フレーバーは必ず自分のブランドと同じ台帳に属する（`resolve_brand_id()`がブランドの`ledger_id`を見て決定し、セッションの現在台帳を上書きする）。新規ブランド名を直接入力した場合のみ、現在の台帳に新規作成する。
  - 台帳の削除は「最後の1つ」と「中身が空でない」場合に拒否する（`src/routes/ledgers.rs`）。

## 画面構成の方針
- フレーバー詳細画面はタブ切替（基本情報／評価・メモ／ミックス）。3パネルすべてを1レスポンスでDOMに描画し、`static/js/tabs.js`がクリックをインターセプトして`.tab-track`の`data-active`属性をCSS `transform`でスライドさせる（`history.replaceState`でURLの`?tab=`も同期）。JS無効時は通常のリンク遷移にフォールバックし、サーバー側（`?tab=`クエリ）が初期表示タブを決める。新しくタブUIを増やす場合もこのパターン（`nav.tabs[data-slide="#id"]` + `.tabs-viewport > .tab-track#id[data-active]`）を踏襲する。
- ミックスは独立した一覧画面を持つ（カード形式、使用フレーバーのサムネ表示）。
- 評価は5段階の星評価、**複数ユーザーが投稿可能**（平均値・投票人数・自分の評価を表示）。
- 残量は0〜100%の連続値。一覧ではバッテリー風アイコン＋%（緑/黄/赤）、詳細では range スライダーで更新。
- 検索はフレーバー名・味の系統（柑橘/果物/トロピカル/香水/お花/清涼感/お菓子）・種類（ダーク/シガー/ブロンド/ノンニコチン）・ブランド・よみがな・フリーワードに対応。
- ライト/ダークモードはCSSカスタムプロパティ + `data-theme`属性切替（`static/js/theme.js`）で実装し、SPA化はしない。
- `/inventory`: 全フレーバーを表形式で一覧できるビュー（フィルタ+列ソート）。

## DBスキーマ（`migrations/0002〜0004_*.sql`）
- `brands` / `flavors` / `mixes` はすべて `owner_user_id` 列を持ち、ユーザーごとに独立（上記のデータ所有モデル通り）。
- `flavors.flavor_kind` は `dark`/`cigar`/`blonde`/`non_nicotine` のCHECK制約付きenum文字列。
- `flavors.remaining_percent`（REAL, 0〜100）が残量の実体。3段階だった`remaining_level`は廃止済み（Batch 3でテーブル再作成により移行）。
- 評価は単一カラムではなく `flavor_ratings` / `mix_ratings`（`(flavor_id|mix_id, user_id)`複合PK）で複数ユーザー対応。`flavors.rating`/`mixes.rating`列は廃止済み。
- 味の系統は固定enumではなく`taste_categories`（`ledger_id`で台帳ごとに独立、`name`/`sort_order`）+ `flavor_taste_categories`中間テーブルで管理する。新しい台帳を作成するときは必ず`taste_category::seed_defaults()`で既定8種（柑橘/果物/トロピカル/香水/お花/清涼感/お菓子/お茶）を登録する（`ledger::ensure_default_ledger()`と`routes/ledgers.rs`の`create()`の両方で呼ぶ）。系統の追加・改名・削除は`/taste-categories`（常にセッションの現在台帳が対象）。系統を削除すると、それを使っていたフレーバーとの紐付け（`flavor_taste_categories`）も合わせて削除する（ブロックせずカスケード削除）。
- ミックスとフレーバーの関連は `mix_flavors` 中間テーブル。`ratio_percent`（配合割合%、任意）と`grams`（使用量g、任意）を持つ。合計100%かの検証はアプリ層。
- `flavors.capacity_grams`（満タン時のグラム数、任意）を設定すると、フレーバー詳細の残量更新フォームがグラム入力に切り替わる（JSでグラム→%に変換してから`percent`として送信、DB上は常に`remaining_percent`のみを保持）。
- `mixes.is_public`（デフォルト非公開）。他ユーザーのミックス一覧には`is_public = 1`のものだけが表示される（自分の一覧には非公開分も含め全件表示）。
- 在庫消費（`POST /mixes/:id/consume`、owner限定）: レシピ内の`grams`が設定済みかつ対象フレーバーに`capacity_grams`が設定されている組み合わせのみ、現在のグラム換算値から`grams`を差し引いて`remaining_percent`を更新する。`capacity_grams`未設定のフレーバーは静かにスキップする（エラーにしない）。消費はミックス登録時ではなく、この「作った」操作をユーザーが明示的に押した時にのみ発生する。
- `mix_comments`: ミックスへの複数ユーザーコメント。`visible_to_others`（投稿者が選択、デフォルト表示）で他ユーザーへの公開を制御。表示クエリは`WHERE visible_to_others = 1 OR user_id = ?`。
- `brands.region`/`brands.reading`/`flavors.reading`: 地域情報・検索用よみがな（任意）。
- `users.is_admin`/`users.bio`/`users.avatar_image_path`: 管理者フラグとプロフィール拡張。
- 新しいテーブル/列を追加するときも `owner_user_id` を持たせ、書き込みはowner本人のみに制限する前提を崩さないこと（ただし評価・コメントのように意図的に複数ユーザー対応にする場合を除く）。
- `ledgers`（`migrations/0006_*.sql`）: `owner_user_id`/`name`。`brands`/`flavors`/`mixes`に`ledger_id`列を追加（nullable、ただしアプリ層では常に設定する前提。登録時に`ledger::ensure_default_ledger()`で最初の台帳を自動作成）。
- SQLiteで列の型変更やCHECK制約変更をしたい場合、`ALTER TABLE ... ADD COLUMN`では対応できないので「新テーブルを作る→INSERT SELECTでコピー→DROP→RENAME」の手順を使う（`migrations/0004_*.sql`参照）。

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

## 管理者（実装済み）
- `users.is_admin`。管理者がいない場合は`db::bootstrap_admin()`が最も古いユーザー（MIN(id)）を自動昇格させる。アプリ起動時（既存DB向け）と登録直後（新規DB向け）の両方で呼ぶこと。
- `/admin`（`src/routes/admin.rs`）は`current_user.is_admin`で自前にガードする（`CurrentUser`抽出だけではログイン確認のみでadmin判定はしないため、ハンドラ内で`if !current_user.is_admin { return Redirect::to("/") }`を必ず書く）。
- `/users`（他ユーザー閲覧用の一覧・プロフィール）は admin ガードの対象外。データ共有モデルの根幹機能なので混同しないこと。

## ホーム画面（実装済み）
- `/`（`src/routes/home.rs`）は常に「自分の現在の台帳」（セッション）を対象に表示する。稼働状況（ブランド/フレーバー/ミックス数・残量20%未満の件数）、最近更新したフレーバー、まだ評価していないフレーバーのおすすめ、評価ランキング（フレーバー・ミックスとも全ユーザー・全台帳横断、ミックスは`is_public = 1`のみ対象）、掲示板（`posts`テーブル、全ユーザー共通・最新20件、本人のみ削除可）を表示する。
- 掲示板はスレッド返信なしのフラットな投稿一覧。新しい機能を足す場合もこの範囲を超える前に設計を確認すること。

## 詳細は
要件の全文は `docs/requirements.md` を参照。開発・デプロイ手順は `.claude/skills/shisha-app-workflow/SKILL.md` を参照。
