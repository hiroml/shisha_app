-- 共有URL用のトークン。NULL = 共有していない。再発行・停止すると以前のURLは無効になる。
ALTER TABLE users ADD COLUMN share_token TEXT;
CREATE UNIQUE INDEX idx_users_share_token ON users(share_token);

-- 「作った」操作の履歴。同じミックスを何度作っても、日付ごとに記録できる。
CREATE TABLE mix_make_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mix_id INTEGER NOT NULL REFERENCES mixes(id) ON DELETE CASCADE,
    made_on TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_mix_make_logs_mix ON mix_make_logs(mix_id);

-- その回に在庫から実際に差し引いた量(%)。取り消し時に同じ量を在庫へ戻す。
CREATE TABLE mix_make_log_items (
    log_id INTEGER NOT NULL REFERENCES mix_make_logs(id) ON DELETE CASCADE,
    flavor_id INTEGER NOT NULL REFERENCES flavors(id) ON DELETE CASCADE,
    percent_used REAL NOT NULL,
    PRIMARY KEY (log_id, flavor_id)
);

-- 掲示板(posts)の置き換え。postsテーブルは過去の投稿を失わないよう残してある。
CREATE TABLE changelog_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE feature_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    is_done INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

INSERT INTO changelog_entries (title, body) VALUES
('共有URLでコレクションを見せられるようになりました',
 'プロフィール右上の「共有」からURLを発行できます。URLを知っている人はログインなしでフレーバー一覧を見られます。URLはいつでも再発行・停止できます。ユーザー一覧は管理者専用になりました。'),
('ミックスの編集・削除と「作った日」の記録に対応しました',
 'フレーバーをブランドから選んで追加できるようになり、配合が色分けの横棒で表示されます。「作った」を押すと日付が残り、間違えた場合は取り消すと在庫も元に戻ります。'),
('有名ブランドをワンクリックで登録できるようになりました',
 'ブランド一覧に有名ブランドが表示され、よみがな・地域・概要が入った状態で登録されます。');
