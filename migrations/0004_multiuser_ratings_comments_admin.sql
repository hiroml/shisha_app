-- 残量: 3段階(INTEGER)から0〜100%の連続値(REAL)に移行。
ALTER TABLE flavors ADD COLUMN remaining_percent REAL;
UPDATE flavors SET remaining_percent = CASE remaining_level
    WHEN 0 THEN 10.0
    WHEN 1 THEN 50.0
    ELSE 100.0
END;
-- SQLite的な事情でCHECK制約付き列を後から追加できないため、作り直す。
CREATE TABLE flavors_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id INTEGER NOT NULL REFERENCES brands(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    box_image_path TEXT,
    flavor_kind TEXT NOT NULL CHECK (flavor_kind IN ('dark', 'cigar', 'blonde', 'non_nicotine')),
    remaining_percent REAL NOT NULL DEFAULT 100 CHECK (remaining_percent >= 0 AND remaining_percent <= 100),
    notes TEXT,
    reading TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (owner_user_id, brand_id, name)
);
INSERT INTO flavors_new (id, owner_user_id, brand_id, name, box_image_path, flavor_kind, remaining_percent, notes, reading, created_at, updated_at)
    SELECT id, owner_user_id, brand_id, name, box_image_path, flavor_kind, remaining_percent, notes, reading, created_at, updated_at FROM flavors;

-- 複数ユーザー評価(フレーバー)。既存のrating列は所有者自身の評価として移行する。
CREATE TABLE flavor_ratings (
    flavor_id INTEGER NOT NULL REFERENCES flavors(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 5),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (flavor_id, user_id)
);
INSERT INTO flavor_ratings (flavor_id, user_id, rating)
    SELECT id, owner_user_id, rating FROM flavors WHERE rating IS NOT NULL;

DROP TABLE flavors;
ALTER TABLE flavors_new RENAME TO flavors;
CREATE INDEX IF NOT EXISTS idx_flavors_owner ON flavors(owner_user_id);
CREATE INDEX IF NOT EXISTS idx_flavors_brand ON flavors(brand_id);
CREATE INDEX IF NOT EXISTS idx_flavors_name ON flavors(name);
CREATE INDEX IF NOT EXISTS idx_flavor_ratings_flavor ON flavor_ratings(flavor_id);

-- 複数ユーザー評価(ミックス)
CREATE TABLE mix_ratings (
    mix_id INTEGER NOT NULL REFERENCES mixes(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    rating INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 5),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (mix_id, user_id)
);
INSERT INTO mix_ratings (mix_id, user_id, rating)
    SELECT id, owner_user_id, rating FROM mixes WHERE rating IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_mix_ratings_mix ON mix_ratings(mix_id);

CREATE TABLE mixes_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (owner_user_id, name)
);
INSERT INTO mixes_new (id, owner_user_id, name, notes, created_at, updated_at)
    SELECT id, owner_user_id, name, notes, created_at, updated_at FROM mixes;
DROP TABLE mixes;
ALTER TABLE mixes_new RENAME TO mixes;
CREATE INDEX IF NOT EXISTS idx_mixes_owner ON mixes(owner_user_id);

-- ミックスのコメント: 所有者以外も投稿可能。投稿者ごとに他ユーザーへの表示/非表示を選べる。
CREATE TABLE mix_comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mix_id INTEGER NOT NULL REFERENCES mixes(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    visible_to_others INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_mix_comments_mix ON mix_comments(mix_id);

-- 管理者アカウント、プロフィール拡充
ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN bio TEXT;
ALTER TABLE users ADD COLUMN avatar_image_path TEXT;
