-- フレーバーの目印（お気に入り・苦手）。台帳に属し、編集メンバーと共有する。
ALTER TABLE flavors ADD COLUMN mark TEXT NOT NULL DEFAULT '' CHECK (mark IN ('', 'favorite', 'dislike'));

INSERT INTO changelog_entries (title, body) VALUES
('フレーバーに「お気に入り」と「苦手」を付けられるようになりました',
 'フレーバーの一覧や詳細のボタンで目印を付けられます。フレーバー一覧では、目印で絞り込めます。');
