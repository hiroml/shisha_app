CREATE TABLE taste_categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ledger_id INTEGER NOT NULL REFERENCES ledgers(id),
    name TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(ledger_id, name)
);

INSERT INTO taste_categories (ledger_id, name, sort_order)
SELECT l.id, v.name, v.sort_order
FROM ledgers l
CROSS JOIN (
    SELECT 1 AS sort_order, '柑橘' AS name UNION ALL
    SELECT 2, '果物' UNION ALL
    SELECT 3, 'トロピカル' UNION ALL
    SELECT 4, '香水' UNION ALL
    SELECT 5, 'お花' UNION ALL
    SELECT 6, '清涼感' UNION ALL
    SELECT 7, 'お菓子' UNION ALL
    SELECT 8, 'お茶'
) v;

CREATE TABLE flavor_taste_categories (
    flavor_id INTEGER NOT NULL REFERENCES flavors(id),
    taste_category_id INTEGER NOT NULL REFERENCES taste_categories(id),
    PRIMARY KEY (flavor_id, taste_category_id)
);

INSERT INTO flavor_taste_categories (flavor_id, taste_category_id)
SELECT ftt.flavor_id, tc.id
FROM flavor_taste_tags ftt
JOIN flavors f ON f.id = ftt.flavor_id
JOIN taste_categories tc ON tc.ledger_id = f.ledger_id AND tc.name = (
    CASE ftt.taste_tag
        WHEN 'citrus' THEN '柑橘'
        WHEN 'fruit' THEN '果物'
        WHEN 'tropical' THEN 'トロピカル'
        WHEN 'perfume' THEN '香水'
        WHEN 'floral' THEN 'お花'
        WHEN 'minty' THEN '清涼感'
        WHEN 'sweet' THEN 'お菓子'
    END
);

DROP TABLE flavor_taste_tags;
