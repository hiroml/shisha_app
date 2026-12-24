-- 有名ブランドの定義にあった綴りの誤り（alfakhama, MARAKI）を、登録済みのデータでも直す。
CREATE TEMP TABLE spelling_fixes AS
SELECT wrong.id AS wrong_id, wrong.owner_user_id, wrong.ledger_id, names.name, names.old_reading, names.reading,
       -- 正しい綴りのブランドも持っている場合、その統合先（同じ台帳のものだけ）
       (SELECT MIN(c.id) FROM brands c
        WHERE c.ledger_id = wrong.ledger_id AND REPLACE(LOWER(c.name), ' ', '') = names.right_key) AS right_id
FROM brands wrong
JOIN (SELECT 'alfakhama' AS wrong_key, 'alfakhamah' AS right_key, 'Al Fakhamah' AS name, 'アルファカマ' AS old_reading, 'アルファハマ' AS reading
      UNION ALL SELECT 'maraki', 'malaki', 'MALAKI', '', '') names
  ON REPLACE(LOWER(wrong.name), ' ', '') = names.wrong_key;

-- 統合先があれば、フレーバーを移してから空になった誤りのブランドを削除する。
-- 統合先に同名のフレーバーがあるものは移さず、そのブランドも残す。
UPDATE flavors
SET brand_id = (SELECT right_id FROM spelling_fixes WHERE wrong_id = flavors.brand_id)
WHERE brand_id IN (SELECT wrong_id FROM spelling_fixes WHERE right_id IS NOT NULL)
  AND NOT EXISTS (
    SELECT 1 FROM flavors other
    JOIN spelling_fixes s ON s.right_id = other.brand_id
    WHERE s.wrong_id = flavors.brand_id AND other.name = flavors.name
  );
DELETE FROM brands
WHERE id IN (SELECT wrong_id FROM spelling_fixes WHERE right_id IS NOT NULL)
  AND NOT EXISTS (SELECT 1 FROM flavors WHERE brand_id = brands.id);

-- 正しい綴りのブランドがなければ、名前とよみがなを直す。
UPDATE OR IGNORE brands
SET name = (SELECT name FROM spelling_fixes WHERE wrong_id = brands.id),
    reading = (SELECT CASE WHEN brands.reading = s.old_reading THEN s.reading ELSE brands.reading END
               FROM spelling_fixes s WHERE s.wrong_id = brands.id)
WHERE id IN (SELECT wrong_id FROM spelling_fixes WHERE right_id IS NULL);

DROP TABLE spelling_fixes;
