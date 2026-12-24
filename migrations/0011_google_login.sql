-- Googleアカウントの識別子(sub)。連携していなければNULL。
-- Googleで新規登録したユーザーはパスワードを持たず、password_hashは空文字になる。
ALTER TABLE users ADD COLUMN google_sub TEXT;
CREATE UNIQUE INDEX idx_users_google_sub ON users(google_sub);
