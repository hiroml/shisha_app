# Googleログインの設定手順

設定が揃うまでは、Googleのボタンは表示されず、ユーザー名とパスワードのログインだけが使える。

## 1. Google Cloudで認証情報を作る
1. https://console.cloud.google.com/ を開き、プロジェクトを作成する（名前は自由。例: Shisha Cellar）。
2. 「Google Auth Platform」を開き、アプリ名とメールアドレスを入力する。対象は「外部」を選ぶ。
3. https://console.cloud.google.com/auth/audience （英語表示では「Audience」）を開き、「アプリを公開」を押して本番環境にする。開く前に、画面上部で手順1のプロジェクトを選ぶ。「開始」と出るときは手順2が終わっていない。ボタンが押せない、または見つからないときは飛ばしてよい（このアプリが使う`openid`と`profile`だけなら、テスト中でもテストユーザー以外がログインできるとGoogleは案内している）。
4. 「クライアント」→「クライアントを作成」で、種類は「ウェブアプリケーション」を選ぶ。
5. 「承認済みのリダイレクトURI」に次を追加する。末尾まで一致している必要がある。
   - 本番: `https://shisha-cellar.fly.dev/auth/google/callback`
   - 手元で試す場合: `http://localhost:3000/auth/google/callback`
6. 表示されたクライアントIDとクライアントシークレットを控える。シークレットはチャットやGitに貼らない。

使うのは`openid`と`profile`（名前）だけで、メールアドレスは取得しない。

## 2. Fly.ioに登録する
Fly.ioの管理画面で`shisha-cellar`→「Secrets」を開き、`GOOGLE_CLIENT_ID`と`GOOGLE_CLIENT_SECRET`を登録する。反映されるとアプリが再起動する。`PUBLIC_URL`は`fly.toml`に設定済み。

## 3. 使い方
- すでにアカウントがある人: パスワードでログイン →「プロフィールを編集」→「Googleと連携する」。
- 新しい人: ログイン画面の「Googleで続ける」→ 表示名を確認して作成。

## 仕組みと注意点
- 処理は`src/google.rs`（Googleとの通信）と`src/routes/google.rs`（画面とセッション）。`users.google_sub`で本人を識別する。
- Googleで新規作成した人はパスワードを持たないため、連携を解除できない。
- 既存アカウントとは自動で結び付けない。誤って別のアカウントを作らないよう、初回は確認画面を出す。
