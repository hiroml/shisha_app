-- 原価の計算用。price_yenはcapacity_grams分の購入価格。
ALTER TABLE flavors ADD COLUMN price_yen REAL;

-- ブランドの標準価格を、ユーザーが変えたときだけ保存する。行がなければ有名ブランドの既定値を使う。
CREATE TABLE brand_prices (
    brand_id INTEGER NOT NULL REFERENCES brands(id) ON DELETE CASCADE,
    grams REAL NOT NULL,
    yen REAL NOT NULL,
    PRIMARY KEY (brand_id, grams)
);

INSERT INTO changelog_entries (title, body) VALUES
('ミックスの原価がわかるようになりました',
 'フレーバーに値段と内容量を登録すると、1gあたりの単価とミックスの原価を計算します。値段が未入力のものは、ブランドの標準価格から計算します。標準価格はブランドの編集画面で変えられます。'),
('ブランドを、中のフレーバーごと削除できるようになりました',
 'ブランドの編集画面から削除できます。フレーバーは詳細画面からも削除できます。ミックスで使っているものは、先にミックスから外してください。');
