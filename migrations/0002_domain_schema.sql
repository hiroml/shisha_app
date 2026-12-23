-- brands / flavors / mixes はユーザーごとに完全に独立（owner_user_idで所有）。
-- 書き込みは本人のみ、閲覧は認証済み全ユーザーに許可する想定（アプリ層で制御）。

CREATE TABLE IF NOT EXISTS brands (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    logo_image_path TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (owner_user_id, name)
);
CREATE INDEX IF NOT EXISTS idx_brands_owner ON brands(owner_user_id);

-- flavor_kind: dark=ダーク, cigar=シガー, blonde=ブロンド
-- remaining_level: 0=残りわずか, 1=半分程度, 2=十分
CREATE TABLE IF NOT EXISTS flavors (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id INTEGER NOT NULL REFERENCES brands(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    box_image_path TEXT,
    flavor_kind TEXT NOT NULL CHECK (flavor_kind IN ('dark', 'cigar', 'blonde')),
    remaining_level INTEGER NOT NULL DEFAULT 2 CHECK (remaining_level IN (0, 1, 2)),
    rating INTEGER CHECK (rating BETWEEN 1 AND 5),
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (owner_user_id, brand_id, name)
);
CREATE INDEX IF NOT EXISTS idx_flavors_owner ON flavors(owner_user_id);
CREATE INDEX IF NOT EXISTS idx_flavors_brand ON flavors(brand_id);
CREATE INDEX IF NOT EXISTS idx_flavors_name ON flavors(name);

-- taste_tag: citrus=柑橘, fruit=果物, tropical=トロピカル, perfume=香水,
--            floral=お花, minty=清涼感, sweet=お菓子
CREATE TABLE IF NOT EXISTS flavor_taste_tags (
    flavor_id INTEGER NOT NULL REFERENCES flavors(id) ON DELETE CASCADE,
    taste_tag TEXT NOT NULL CHECK (
        taste_tag IN ('citrus', 'fruit', 'tropical', 'perfume', 'floral', 'minty', 'sweet')
    ),
    PRIMARY KEY (flavor_id, taste_tag)
);

CREATE TABLE IF NOT EXISTS mixes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    notes TEXT,
    rating INTEGER CHECK (rating BETWEEN 1 AND 5),
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (owner_user_id, name)
);
CREATE INDEX IF NOT EXISTS idx_mixes_owner ON mixes(owner_user_id);

-- ratio_percent: 使用フレーバーの配合割合(%)。合計100%になるかはアプリ層で検証する。
CREATE TABLE IF NOT EXISTS mix_flavors (
    mix_id INTEGER NOT NULL REFERENCES mixes(id) ON DELETE CASCADE,
    flavor_id INTEGER NOT NULL REFERENCES flavors(id) ON DELETE CASCADE,
    ratio_percent REAL CHECK (ratio_percent IS NULL OR (ratio_percent > 0 AND ratio_percent <= 100)),
    PRIMARY KEY (mix_id, flavor_id)
);
