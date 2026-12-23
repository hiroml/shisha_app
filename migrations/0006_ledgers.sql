CREATE TABLE ledgers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

INSERT INTO ledgers (owner_user_id, name)
SELECT id, 'マイコレクション' FROM users;

ALTER TABLE brands ADD COLUMN ledger_id INTEGER REFERENCES ledgers(id);
ALTER TABLE flavors ADD COLUMN ledger_id INTEGER REFERENCES ledgers(id);
ALTER TABLE mixes ADD COLUMN ledger_id INTEGER REFERENCES ledgers(id);

UPDATE brands SET ledger_id = (
    SELECT id FROM ledgers WHERE ledgers.owner_user_id = brands.owner_user_id ORDER BY ledgers.id LIMIT 1
);
UPDATE flavors SET ledger_id = (
    SELECT id FROM ledgers WHERE ledgers.owner_user_id = flavors.owner_user_id ORDER BY ledgers.id LIMIT 1
);
UPDATE mixes SET ledger_id = (
    SELECT id FROM ledgers WHERE ledgers.owner_user_id = mixes.owner_user_id ORDER BY ledgers.id LIMIT 1
);
