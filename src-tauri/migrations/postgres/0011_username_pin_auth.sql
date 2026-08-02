-- Test/seed data only; re-seed after this migration runs.
-- Prerequisite: users must have no referencing rows. All five FKs into users
-- (sales, payments, purchases, stock_movements, summary_by_cashier) are NO ACTION,
-- so this DELETE aborts the migration -- and therefore app startup -- if any exist.
-- Clear those tables first if you hit that.
DELETE FROM users;
ALTER TABLE users DROP COLUMN email;
ALTER TABLE users ADD COLUMN username text NOT NULL;
ALTER TABLE users ADD CONSTRAINT users_username_key UNIQUE (username);
ALTER TABLE users RENAME COLUMN password_hash TO pin_hash;
