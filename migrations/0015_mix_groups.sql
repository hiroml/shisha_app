-- ミックスのお気に入りとグループ。どちらも台帳に属し、編集メンバーと共有する。
ALTER TABLE mixes ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0;

CREATE TABLE mix_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ledger_id INTEGER NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (ledger_id, name)
);
CREATE TABLE mix_group_items (
    group_id INTEGER NOT NULL REFERENCES mix_groups(id) ON DELETE CASCADE,
    mix_id INTEGER NOT NULL REFERENCES mixes(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, mix_id)
);
CREATE INDEX idx_mix_group_items_mix ON mix_group_items(mix_id);

INSERT INTO changelog_entries (title, body) VALUES
('ミックスのお気に入りとグループができました',
 'ミックスに★を付けると、一覧の一番上に表示されます。グループを作って分けることもでき、グループでの絞り込みや検索、見出しごとの開閉ができます。');
