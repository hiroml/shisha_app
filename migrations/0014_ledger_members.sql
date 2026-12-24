-- 台帳の編集メンバー。招待URL(invite_token)を開いたログイン中のユーザーが参加する。
-- 閲覧用の共有URL(users.share_token)とは別に管理する。
ALTER TABLE ledgers ADD COLUMN invite_token TEXT;
CREATE UNIQUE INDEX idx_ledgers_invite_token ON ledgers(invite_token);
CREATE TABLE ledger_members (
    ledger_id INTEGER NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (ledger_id, user_id)
);
CREATE INDEX idx_ledger_members_user ON ledger_members(user_id);

-- 画像の配信時に、その画像を見てよいかをパスから調べるため。
CREATE INDEX idx_brands_logo ON brands(logo_image_path);
CREATE INDEX idx_flavors_image ON flavors(box_image_path);

-- starlineはバージニア葉のタバコ製品なので、有名ブランドから登録したときの種別を直す。
UPDATE brands SET primary_kind = 'blonde'
WHERE LOWER(TRIM(name)) = 'starline' AND primary_kind = 'non_nicotine';

INSERT INTO changelog_entries (title, body) VALUES
('台帳ごとの統計画面ができました',
 'メニューの「統計」から、種類・味の系統・ブランド・残量・評価などをグラフで確認できます。'),
('台帳を他の人と一緒に編集できるようになりました',
 '「台帳」の画面で招待URLを発行できます。アカウントを持っている人がURLを開くと、その台帳を編集できるようになります。閲覧用の共有URLとは別のものです。'),
('共有URLの画面が見やすくなりました',
 'ブランド・フレーバー・ミックス・在庫・味の系統・統計を、自分の台帳と同じ画面で見てもらえます。'),
('フレーバー一覧を並び替えられるようになりました',
 '名前・ブランド・味の系統・種類・残量・登録日で並び替えられます。同じ項目をもう一度押すと逆順になります。');
