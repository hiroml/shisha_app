-- ユーザーが自分でロゴを削除したブランド。同梱ロゴの自動補完の対象から外す。
ALTER TABLE brands ADD COLUMN logo_removed INTEGER NOT NULL DEFAULT 0;
