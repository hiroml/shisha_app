-- ミックスの画像（任意）。NULLなら、使っているフレーバーの画像を並べて表示する。
ALTER TABLE mixes ADD COLUMN image_path TEXT;

INSERT INTO changelog_entries (title, body) VALUES
('ミックスに画像を付けられるようになりました',
 'ミックスの追加・編集画面で画像を選べます。選ばない場合は、これまでどおりフレーバーの画像を並べて表示します。'),
('有名ブランドにBlackBurnを追加しました',
 'ブランド一覧から登録できます。国内の販売価格が確認できなかったため、標準価格はブランドの編集画面で入力してください。');
