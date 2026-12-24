# 作業引き継ぎメモ（2026-12-24時点）

このファイルはセッション間（クラウド環境への引き継ぎ含む）の引き継ぎ用。今回はクラウド側がこのブランチを
cloneして続きをやるためにあえてコミットしている。読み終えて不要になったら削除するコミットをしてよい。

## 直前の状態: ビルドは直り、ナビのアバター機能＋バグ修正まで完了

ヘッダーのアバター+プロフィールリンク機能（`current_user_id`/`current_user_avatar`を19テンプレート全てに展開）
が完了し、`cargo build` / `cargo fmt` / `cargo clippy --all-targets -- -D warnings` 全て green。
ローカルで動作確認済み（ヘッダーの `{{ display_name }} さん` がプロフィールへのリンクになり、左にアバター
（未設定時はプレースホルダー）が表示される。在庫管理のバグ修正も確認済み）。

**この状態のコミット・pushはこれから行う**（この後の指示を参照）。

## なぜこの変更をしているか

ユーザー要望: 「右上の<自分の名前>さんからプロフィールを表示できるようにしてほしい。またアイコンを名前の左に表示したい。」

- `src/auth.rs`: `CurrentUser` に `avatar_image_path: Option<String>` を追加済み（`FromRequestParts`のSELECT文にも追加済み、`users`テーブルに既にある列を使うだけなので追加のマイグレーション不要）。
- `templates/_nav.html`: 右上の `{{ display_name }} さん` を `<a href="/users/{{ current_user_id }}">` でラップし、左にアバター画像（`current_user_avatar`があれば`<img>`、無ければプレースホルダーの丸）を表示するよう変更済み。
- `static/css/style.css`: `.app-nav-user`をリンクのスタイルに変更、`.app-nav-avatar`/`.app-nav-avatar--placeholder`を追加済み。
- Askamaの`{% include "_nav.html" %}`は親テンプレートの構造体のフィールドをそのまま共有する仕組みなので、`_nav.html`をincludeしている**全19テンプレート**のRust構造体に`current_user_id`/`current_user_avatar`を追加する必要がある（機械的だが19ファイル分の作業）。

`_nav.html`をincludeしているテンプレート一覧（19個）:
home.html, mix_show.html, mix_new.html, flavor_edit.html, flavor_show.html, inventory.html,
mixes_list.html, brands_list.html, flavors_list.html, taste_categories.html, ledgers.html,
brand_show.html, brand_edit.html, brand_new.html, profile_edit.html, user_show.html,
admin_dashboard.html, flavor_new.html, users_list.html

対応済み: admin.rs(1), brands.rs(List/New済み、Show/Edit未), flavors.rs(List/New/Show/Edit 全4つ済み),
inventory.rs(1), ledgers.rs(1), mixes.rs(List/New/Show 全3つ済み), taste_categories.rs(1), users.rs(List/Show/Edit 全3つ済み)。
未対応: brands.rs の BrandShowTemplate構築・BrandEditTemplate定義+構築、home.rs（後述の理由で書き直し予定）。

## このセッションで完了したこと（ビルド修正より前）

1. **GitHub Dependabotのmoderate脆弱性アラート調査**（`rsa` crate, RUSTSEC-2023-0071）:
   - `cargo build -v` の詳細ログで確認した結果、`rsa`も`sqlx-mysql`も**実際には一度もコンパイルされていない**ことを確認（sqlxのCargo.lockはオプション依存を全部先読み解決するが、実際の機能セットでは使われない）。つまり実害はゼロ。
   - `Cargo.toml`の`sqlx`依存に`default-features = false`を追加（実害修正ではないが、無駄な機能面の縮小という軽微な改善。ビルド・テスト・動作確認済み）。
   - `.github/workflows/ci.yml`の`security-audit`ジョブのコメントを、上記の確証（verboseビルドで非コンパイル確認済み）を反映して更新。
   - **根本修正（sqlx 0.8→0.9 + axum 0.7→0.8へのアップグレード）はまだ未着手**。破壊的変更を伴う大きめの作業のため保留中。Dependabotが開いているPRが来たら対応する方針は維持。
   - これらの変更（Cargo.toml, Cargo.lock, ci.ymlコメント）はまだコミットされていない。

2. **重大バグ修正**: 在庫管理画面などでブランド/種類を1個しか登録していない状態で絞り込むと
   `Failed to deserialize query string: cannot parse integer from empty string` というエラーになる不具合。
   原因: `<select>`の「すべて」オプション(`value=""`)を選ぶとクエリ文字列に`brand_id=`（空文字）が付き、
   axumの`Query<T>`抽出で`Option<i64>`が空文字のパースに失敗していた。
   - `src/models.rs`に`empty_string_as_none<'de, D, T>`という共通デシリアライザ関数を追加。
   - 以下の構造体の`Option<i64>`系フィールド全てに`#[serde(default, deserialize_with = "empty_string_as_none")]`を付与:
     - `src/routes/flavors.rs`: `FlavorSearchQuery`（taste_category_id, brand_id, user_id, ledger_id）、`NewFlavorQuery`（brand_id）
     - `src/routes/inventory.rs`: `InventoryQuery`（brand_id, user_id, ledger_id）
     - `src/routes/mixes.rs`: `MixSearchQuery`（brand_id, user_id, ledger_id）
     - `src/routes/brands.rs`: `ListQuery`（user_id, ledger_id）
   - この修正は完了しており、ビルドが直ったら動作確認（ブランド1件だけの状態で絞り込みをして500/400にならないこと）をしてからコミットする。

3. **AskUserQuestionで確定した方針**（下の「新しい要望一覧」の該当項目に反映済み）:
   - 評価ランキング（ホーム画面）: 全ユーザー横断ではなく**自分の台帳内に範囲を狭めて残す**。
   - 掲示板: **システムの変更記録（チェンジログ）+ 要望送信フォーム**に置き換える（後述の通り、一度「全ユーザー横断の活動履歴」で合意しかけたが、ユーザーが追加要望で「掲示板の代わりにシステムの変更記録を残したい」と明確に上書きしたので、**最新の指示（チェンジログ＋要望フォーム）を正とする**）。
   - 有名ブランドテンプレート: クリックしたら**即座にブランドを作成**（確認画面を挟まない）。
   - ユーザー一覧・他ユーザー閲覧の方式を全面的に見直す件: `/users`一覧をadmin限定にし、共有トークンURL方式に変える際、**`?user_id=`で直接見られるブランド/フレーバー/ミックス/在庫一覧も同様に共有トークン経由のみに制限する**（＝ログインしていれば誰でも他人のデータを見られる、という現在の全データ閲覧モデルの根本変更）。

## 新しい要望一覧（`docs/requirements.md`の「## 追加要件」セクション、まだ実装していないもの）

`docs/requirements.md`の187行目以降に全文がある。優先度・実装方針の見立てつきで整理すると:

### A. ホーム画面の作り直し（未着手）
- おすすめフレーバー（未評価のもの）→ 廃止。ミックス履歴から「よく使うフレーバー」（mix_flavorsでの使用回数が多い）/「まだ使っていないフレーバー」（mix_flavorsに一度も出てこない）に変更。現在の台帳スコープ。
- 評価ランキング: 全ユーザー横断 → **自分の台帳内**の評価ランキングに変更（決定済み）。
- 掲示板（`posts`テーブル、フリーフォーム投稿）→ 廃止し、以下に置き換え（決定済み）:
  - **チェンジログ**: メンテナンス記録・追加機能の説明を残す欄。管理者（自分）が更新していくもの。DBテーブルで持たせるか、コード内の定数で持たせるか要検討（ユーザー向けではなく開発者＝私が追記していく想定なので、admin専用の簡単な追加フォーム + 一覧表示、くらいが良さそう）。
  - **要望送信フォーム**: チェンジログの右側に配置。「問い合わせ先の通達先はまだ未定。おすすめあったら教えて」とのことなので、**まずはDBに保存してadminダッシュボードで閲覧する方式を推奨**として提案済み（外部通知（メール/Slack等）は後回し）。実装時にこの推奨で進めてよいか一声かけるか、このまま進めるかは状況次第。
  - 統計（ブランド数/フレーバー数/ミックス数/残量少ない数）をグラフ・図で表示したい、という要望もあり。**チャートを書く前に`dataviz`スキルを必ずロードすること**（このリポジトリのスキル一覧に`dataviz`がある）。

### B. UI細部の修正（未着手、単純作業）
- フレーバー一覧の台帳切替ボタン（`.ledger-tab`）で「マイコレクション」等の文字がボタンからはみ出す → CSS修正（`white-space`/`padding`/`min-width`等を見直す）。
- 全体的に「名前を変更」「削除」ボタンのUIが不一致 → 洗い出して統一（`.button`/`.button--secondary`に加えて削除用に`.button--danger`のようなクラスを新設すると良さそう）。

### C. 有名ブランドテンプレート関連（未着手、一番時間がかかりそうな部分）
- 現在 `/brands/new` にある有名ブランドテンプレート（`src/routes/brands.rs`の`BRAND_TEMPLATES_*`定数）を、**新規作成画面ではなくブランド一覧画面（`/brands`）にデフォルト表示**する形に変更（決定済み: クリックで即座にブランド作成）。
- 各ブランドの「よみがな」「概要」を**私（Claude）が調査して埋める**。
- ロゴ画像を**ネットから探して**保存する。ダウンロードがうまくいかない場合は保存先パスと元のURLをユーザーに伝えて手動入手してもらう約束になっている。
  - **要確認**: このBashサンドボックスから任意の外部画像URLに`curl`でアクセスできるか未検証（GitHub/Fly.ioへのアクセスは確認済みだが、一般のブランド公式サイトやロゴ配布元への到達性は別途確認が必要）。まずテストしてから進めること。
  - ロゴの保存先は `UPLOAD_DIR`（本番 `/data/uploads`、ローカル `data/uploads`）配下。テンプレート用に新規作成するブランドのlogo_image_pathは、他の新規アップロードと同じ形式（`brands/<id>/...`）で保存すれば既存の表示コードがそのまま使える。
  - 対象ブランド一覧（`src/routes/brands.rs`の定数参照）: ノンニコチン=korodo, Chabacco, starline, tombacco／ブロンド=Al Fakher, Mazaya, Al Waha, Afzal, Starbuzz, Fumari, Social Smoke, dozaj, debaj, oduman, Golden Layalina, khaleej, royal smokin, alfakhama, LIRRA, MARAKI／ダーク=DARKSIDE, DOZAJ BLACK, KISMET, MEZZA, DEUS／シガー=KRAKEN, Bonche（計27ブランド）。

### D. フレーバー残量のグラム入力UI改善（未着手）
- 現状の数値input(`<input type="number">`)がUIに合っていない、という指摘。
- 「横棒のクリックで大まかなグラム数を入力できるようにしたい(100%のうち真ん中あたりで50%のグラム数が選択できる)」→ 残量バー（`.battery`風の見た目）をクリック/ドラッグして位置から%・gを算出するカスタムスライダーを作る。`templates/flavor_show.html`の`capacity_grams_rounded`がある場合の残量更新フォーム（現状は`<input type="number" id="remaining-grams-input">`とJSでの%変換）を置き換える。

### E. ミックス関連の作り直し（未着手、これも規模が大きい）
- **誤操作対策**: 「作った（在庫を消費）」ボタンや公開/非公開切替など、押し間違えると困るボタンに確認ステップを追加したい（`onsubmit="return confirm(...)"`で十分。これはArtifactではなく実際にデプロイしているWebアプリなのでネイティブ`confirm()`が使える）。ミックス画面右上のボタン群をもっと目立たせてほしいとの指摘も。
- **公開/非公開のデフォルト反転**: 現状は「公開する」チェックボックス（デフォルト非公開）。これを「デフォルト公開、非公開にする時だけチェック」に反転。チェックボックスのUI自体も見直してほしいとのこと（トグルスイッチ風など）。
- **フレーバー選択UIの刷新**: 現状はチェックボックス一覧（`templates/mix_new.html`）。フレーバー数が増えると大変なので、ブランド→フレーバーの選択画面（フレーバー新規作成時の`/brands?pick_for=flavor`のような導線）を追加し、選んだら画面遷移せずに右側の「選択中リスト」に追加される形にしたい。選択中リストでは g数/%の指定・削除ができ、フレーバーの種類ごとに色分けした横棒で%を表示したい。一つ選んだら同じ画面のまま次を選べるようにする（＝htmxの部分更新が適している。`static/js/htmx.min.js`は既にvendor済み）。
- **ミックスの削除・編集ができない**: `src/routes/mixes.rs`に削除ルート(`POST /mixes/:id/delete`)が存在しない。編集も「メモ」欄の更新しかできず、使用フレーバーの構成を後から変えられない。両方追加が必要。
- **同名ミックスが登録できない問題**: `mixes`テーブルに`UNIQUE (owner_user_id, name)`制約があるため、同じ名前で「作り直し」を記録できない。ユーザーは「作った日付を記録して管理するか、同名でも記録できるようにするか検討してほしい」とのこと。
  - **私の見立て（まだ確認は取っていない）**: 既に実装済みの「作った（在庫を消費）」ボタン（`POST /mixes/:id/consume`）を複数回押せる設計になっているので、ミックスの行自体を複製するのではなく、**「作った」を押すたびに日時を記録する`mix_make_log`的なテーブル**を新設し、ミックス詳細画面に「作った日」の履歴として表示する方式が自然で良さそうだと考えている。ただしこれはまだユーザーに確認していない設計判断なので、着手前に一声かけるか、提案として明示してから進めること。

### F. プロフィール・ユーザー閲覧の全面的な見直し（未着手、既存のデータ所有モデルに関わる大きめの変更）
- `/users`（ユーザー一覧）を**admin限定**にする（これは実は当初のQA決定(#16)で既に決まっていたはずが、過去のセッションで実装時に「データ共有モデルの根幹機能だから」という理由で誤ってadmin対象外にしてしまっていた模様。`.claude/skills/shisha-app-architecture/SKILL.md`にその旨の記載あり。今回のユーザー指摘で本来の決定に戻す形になる）。
- 他ユーザーのプロフィール・コレクションを見せたい場合は、プロフィールページ右上の「共有」ボタンから**固有の共有トークン付きURL**を発行する方式にする。連番の`user_id`ベースのURLだと共有していない人にも推測されて見られてしまうため。
- **決定済み（AskUserQuestionで確認）**: `?user_id=`で直接アクセスできる`/brands`・`/flavors`・`/mixes`・`/inventory`の他ユーザー閲覧も、同様に共有トークン経由でないとアクセスできないように制限する。
- 実装イメージ: `users`テーブルに`share_token TEXT UNIQUE`列を追加（ランダム生成、本人が明示的に発行/再発行できるボタン付き）。新しいルート（例: `GET /u/:token`）でその人のプロフィール・一覧への閲覧セッション的なものを確立する設計が必要（Cookieにトークンを紐付けて以後`?user_id=`相当のアクセスを許可する、あるいは全ての他ユーザー閲覧URLにトークンをクエリパラメータとして必須にする、など複数のやり方がある。本格的に手を付ける前に設計を軽く整理してから進めるのが良い）。

## 次にやること（優先順）

1. ~~ビルドを直す~~ → 完了。~~ローカル動作確認~~ → 完了。
2. ここまで（脆弱性調査＋バグ修正＋ナビアバター機能、Cargo.toml/lock, ci.yml, models.rs, auth.rs, 各routes/*.rs, templates/_nav.html, style.css の変更一式）をコミット・プッシュ・CI/Deploy確認・本番ヘルスチェック（今までのバッチと同じ流れ）。**まだ未実施** — 次のセッション/エージェントがこれを最初にやること。
3. その後、上記A〜Fを順番に実装していく。Cは外部画像ダウンロードの可否を先に検証すること。E・Fは特に規模が大きいので、着手前にユーザーに一声かけてから進めるのが安全（E-④の`mix_make_log`案やFのトークン方式の具体設計など）。

## 参考: このセッションで判明した設計上の注意点

- Askamaの`{% include %}`は親テンプレート構造体のフィールドをそのまま共有するので、ナビのような全ページ共通パーツに新しいデータを渡したい場合、**それをincludeしている全テンプレートのRust構造体**に手を入れる必要がある（今回で言う19ファイル）。次に同様の共通パーツ変更をする時も同じ作業量になることを見越しておく。
- `axum`の`Query<T>`で`Option<i64>`を使うフィールドが`<select>`の空文字オプションから来る場合は、必ず`empty_string_as_none`（`src/models.rs`）を使う。新しいフィルタUIを作る時もこのパターンを踏襲すること。
