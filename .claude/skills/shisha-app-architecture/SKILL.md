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

## 閲覧・編集の権限（最優先。下の古い記述と食い違うときはこちらが正しい）
- 画面を開いている人と台帳は、`src/access.rs`の`Viewer`（extractor）で扱う。通常の画面（`/brands`など）はログイン必須で編集可、共有画面（`/u/{token}/brands`など、`src/routes/shared.rs`）はログイン不要で閲覧専用。同じハンドラとテンプレートを両方で使う。
- 詳細・更新のハンドラは、必ず`viewer.enter_item(...)`で権限を確認する。`owner_user_id`との比較、`ensure_owner`、`?user_id=`は廃止した。
- テンプレートでは`viewer.can_edit()`で操作を出し分け、リンクは`viewer.url(...)`、画像は`{{ viewer.base() }}/uploads/...`にする。直に`/brands`と書くと、共有画面から外に出てしまう。
- 台帳は招待URL（`ledgers.invite_token`）で参加した`ledger_members`も編集できる。改名・削除・招待は持ち主だけ。登録する行の`owner_user_id`は、操作した人ではなく台帳の持ち主にする。
- 共有画面では、非公開のミックスを件数も含めて出さない。メモとコメントは`viewer.logged_in()`のときだけ見せ、メモの検索も同じ条件にする。
- DBエラーは`?`で`AppError`（`src/error.rs`）に渡す。`let _ =`や`unwrap_or_default()`で隠さない。
- ミックスのお気に入り（`mixes.is_favorite`）とグループ（`mix_groups`、`mix_group_items`）は台帳に属する。変更は`src/routes/mix_groups.rs`、一覧の見出し分けは`mixes.rs`の`into_sections`。共有画面では、公開ミックスがないグループは名前も出さない。
- フレーバーの目印は`flavors.mark`（空・`favorite`・`dislike`）で、これも台帳に属する。
- 統計は`src/routes/stats.rs`（`/stats`）。グラフはHTMLとCSSだけで描く。

## データ所有モデル（重要・一般的なアプリと異なる前提）
- ブランド・フレーバーの「マスタ情報（名前・画像等）」を含めて**全データをユーザーごとに完全に独立管理**する。
- 共有カタログは存在しない。各ユーザーが自分のブランド/フレーバー/残量/評価/メモ/ミックスを持つ。
- 他ユーザーのデータは、**本人が発行した共有URL（`/u/:token`）を開いた人だけ**が閲覧専用で見られる（下の「共有と閲覧権限」）。
- スキーマ設計時は、brands/flavors/mixes等の主要テーブルすべてに owner の user_id を持たせ、書き込み権限は本人のみ、読み取りは本人と共有URLを開いた人に限る想定で設計する。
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
- `mixes.is_public`。登録フォームのデフォルトは公開（「非公開にする」スイッチで0になる。DB列のデフォルトは0のままなので、INSERT時は必ず明示する）。「公開」は共有URLを開いた人に見えるという意味で、非公開ミックスは詳細URLを直接開いても本人以外には見せない（`can_view_mix()`）。
- 「作った」（`POST /mixes/:id/consume`、owner限定）: 1回ごとに`mix_make_logs`へ日付（`made_on`、JST）を残す。レシピの`grams`と対象フレーバーの`capacity_grams`が両方ある組み合わせだけ在庫から差し引き、実際に減らした量を`mix_make_log_items.percent_used`に記録する。取り消し（`POST /mixes/:id/makes/:log_id/undo`）はその量を戻して履歴を消す。同名ミックスの重複登録は不可のままで、「もう一度作った」はこの履歴で表す。
- ミックスの登録・編集は`mix_form.html`を共用する。保存は`save_mix()`が1トランザクションで行い、本人の同じ台帳のフレーバーしか混ぜられない。配合バーの色は`mix_flavors`の登録順（`rowid`）で1〜8、9種類目以降はグレー（`static/js/mix-form.js`と`mix_segments()`でそろえる）。
- `mix_comments`: ミックスへの複数ユーザーコメント。`visible_to_others`（投稿者が選択、デフォルト表示）で他ユーザーへの公開を制御。表示クエリは`WHERE visible_to_others = 1 OR user_id = ?`。
- `brands.region`/`brands.reading`/`flavors.reading`: 地域情報・検索用よみがな（任意）。
- `users.is_admin`/`users.bio`/`users.avatar_image_path`: 管理者フラグとプロフィール拡張。
- 新しいテーブル/列を追加するときも `owner_user_id` を持たせ、書き込みはowner本人のみに制限する前提を崩さないこと（ただし評価・コメントのように意図的に複数ユーザー対応にする場合を除く）。
- `ledgers`（`migrations/0006_*.sql`）: `owner_user_id`/`name`。`brands`/`flavors`/`mixes`に`ledger_id`列を追加（nullable、ただしアプリ層では常に設定する前提。登録時に`ledger::ensure_default_ledger()`で最初の台帳を自動作成）。
- `foreign_keys`はsqlxが既定でONにする。`ON DELETE CASCADE`で参照されているテーブルを下記の手順でDROPすると、**参照元の行も消える**ので、本番データがある`flavors`/`mixes`等の作り直しは避け、列やテーブルの追加で済ませる。
- SQLiteで列の型変更やCHECK制約変更をしたい場合、`ALTER TABLE ... ADD COLUMN`では対応できないので「新テーブルを作る→INSERT SELECTでコピー→DROP→RENAME」の手順を使う（`migrations/0004_*.sql`参照）。

## 認証（実装済み）
- パスワードハッシュ: `argon2`（`src/auth.rs` の `hash_password`/`verify_password`）。
- セッション: `tower-sessions`(0.15系) + `tower-sessions-sqlx-store`(0.16、sqliteフィーチャ)。同じSQLiteプールにセッションテーブルを自動マイグレーション（`SqliteStore::migrate()`）。tower-sessionsとtower-sessions-sqlx-storeはバージョンの組み合わせに注意（core crateのバージョンが一致しないと`SessionStore`トレイトの不一致でコンパイルエラーになる。現状は`tower-sessions = "0.15"` + `tower-sessions-sqlx-store = "0.16"`で解決）。
- Cookieの`Secure`属性は環境変数`COOKIE_SECURE`で制御（本番fly.tomlで`true`、ローカル`.env.example`で`false`）。HTTPS配信でないとブラウザがCookieを送らないため。
- ログイン状態は `CurrentUser`（`src/auth.rs`）というAxum extractorで取得する。ハンドラ引数に`current_user: CurrentUser`を追加するだけで未ログイン時に自動で`/login`へリダイレクトされる。
- **ユーザー登録はオープン登録**（誰でも`/register`から作成可能、招待制ではない）。
- ルート: `GET/POST /register`, `GET/POST /login`, `POST /logout`（`src/routes/auth.rs`）。
- Googleログイン: `src/google.rs`と`src/routes/google.rs`。`users.google_sub`で識別し、環境変数（`GOOGLE_CLIENT_ID`/`GOOGLE_CLIENT_SECRET`/`PUBLIC_URL`）が揃わなければ無効。Googleだけのユーザーは`password_hash`が空文字。詳細は`docs/google-login.md`。
- ログイン試行の回数制限: `src/login_limit.rs`。接続元（`Fly-Client-IP`）＋ユーザー名で5回/15分、接続元の合計で20回/15分。メモリ上で数えるため再起動でリセットされ、複数台構成にするならDBへ移す必要がある。新規登録には制限がない。
- CSRFはSameSite=LaxのCookieで防いでいる（トークンは未実装）。
- `Option<CurrentUser>`は未ログインでも開けるページ用（`OptionalFromRequestParts`を実装済み）。
- テンプレートは`#[derive(Template, WebTemplate)]`を付けるとレスポンスとして返せる（`askama_web`）。ルートのパラメータは`/brands/{id}`の形で書く（axum 0.8）。

## 画面実装（実装済み）
- ルート構成: `src/routes/{brands,flavors,mixes,users}.rs`。それぞれ一覧/新規作成/詳細のハンドラを持つ。
- **他ユーザー閲覧パターン**: 一覧系ハンドラ（`/brands`, `/flavors`, `/mixes`, `/inventory`）はクエリパラメータ`user_id`を受け取り、詳細系はレコードの`owner_user_id`から`is_owner`を算出する。**どちらも必ず`access::can_view()`で許可を確認する**（評価・コメントなど他人のデータへのPOSTも同じ）。
- `is_owner`がfalseのときはテンプレート側で編集フォーム（追加ボタン、残量/評価更新フォーム、メモ編集）を隠し、代わりに読み取り専用のテキスト表示にする。書き込み系POSTエンドポイント（`/flavors/:id/remaining`等）は`ensure_owner`ヘルパーでサーバー側も必ずチェックする（UIを隠すだけでなく二重に防御する）。
- 新しい画面でも他ユーザー閲覧に対応する場合は、このパターン（一覧=`user_id`クエリ、詳細=`is_owner`フラグ）を踏襲すること。
- プロフィール導線: 自分はナビ右上、他人は共有URL → 「プロフィールを見る」。

## 共有と閲覧権限（実装済み）
- `users.share_token`（ランダム、NULL=共有していない）。プロフィール右上の「共有」で発行し、作り直し・停止で以前のURLは即座に無効になる。
- `GET /u/:token`は**ログインなしで見られる唯一のデータ画面**。フレーバー・ブランド・公開ミックスだけを表示し、メモやコメントは出さない。ここに項目を足すときは、誰に見られてもよい情報かを確認する。
- ログイン中に開くとトークンがセッションに入り（`src/access.rs`）、以後その人の一覧・詳細も見られる。判定のたびにDBの現在のトークンと照合する。
- セッションCookieは`SameSite=Lax`。外部アプリから共有URLを開いてもログイン状態が保たれるようにするため。GETで状態を変更するルートを作らないこと。

## 管理者（実装済み）
- `users.is_admin`。管理者がいない場合は`db::bootstrap_admin()`が最も古いユーザー（MIN(id)）を自動昇格させる。アプリ起動時（既存DB向け）と登録直後（新規DB向け）の両方で呼ぶこと。
- `/admin`（`src/routes/admin.rs`）は`current_user.is_admin`で自前にガードする（`CurrentUser`抽出だけではログイン確認のみでadmin判定はしないため、ハンドラ内で`if !current_user.is_admin { return Redirect::to("/") }`を必ず書く）。
- `/users`（ユーザー一覧）もadmin専用。ただし管理者でも、共有URLなしに他人のコレクションは見られない。
- `/admin`で変更記録（`changelog_entries`）の追加・削除と、届いた要望（`feature_requests`）の確認ができる。

## ホーム画面（実装済み）
- `/`（`src/routes/home.rs`）はすべて「自分の現在の台帳」が対象。件数、残量の内訳と種類別のグラフ、最近の更新、ミックスでよく使う/まだ使っていないフレーバー、評価ランキングを表示する。
- 下部は変更記録（全ユーザー共通）と要望フォーム。旧掲示板の`posts`テーブルは過去の投稿を残すためだけに存在し、どこからも使っていない。
- 機能を追加したら、利用者向けの変更記録をマイグレーションのINSERTか`/admin`で追加する。

## 有名ブランドのテンプレート（実装済み）
- 定義は`src/brand_templates.rs`。`/brands`に未登録のものだけ表示し、クリックで即登録する（`POST /brands/from-template`）。
- ロゴは`static/images/brand-logos/<slug>.png|jpg|webp`に置くだけで、一覧に表示され登録時にもコピーされる。出典とロゴの入手先は`docs/brand-templates.md`。

## 共通UI
- ボタンは`.button`に`--secondary`（補助）/`--danger`（削除・取り消し）/`--small`/`--large`を組み合わせる。
- 取り消しにくい操作のフォームには`data-confirm="..."`を付ける（`static/js/nav.js`が確認ダイアログを出す）。
- 760px以下ではナビが左から開くメニューになる。

## テスト
- `src/tests.rs`: `build_app()`をメモリ上のSQLiteで動かす統合テスト。閲覧権限に関わる画面を足したら、ここのURL一覧にも追加する。

## 詳細は
要件の全文は `docs/requirements.md` を参照。開発・デプロイ手順は `.claude/skills/shisha-app-workflow/SKILL.md` を参照。

## 原価（`src/pricing.rs`）
- 単価は「フレーバーの`price_yen`÷`capacity_grams`」。どちらかがなければ、ブランドの標準価格のうち内容量に一番近いサイズから求める（`PriceBook::unit_price`）。
- 標準価格の既定値は`BrandTemplate::prices`にあり、ブランド名の一致で引く。`brand_prices`に行があるのは、ユーザーが既定値から変えたブランドだけ。
- ミックスの原価は`mix_cost`で計算し、保存しない。入力中の表示は`static/js/mix-form.js`に同じ計算があるので、決まりを変えるときは両方直す。
- 価格・原価は編集できる人にだけ見せる（`viewer.can_edit()`）。
