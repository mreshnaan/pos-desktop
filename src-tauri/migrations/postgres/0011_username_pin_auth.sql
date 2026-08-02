DELETE FROM users; -- test/seed data only; re-seed after this migration runs
ALTER TABLE users DROP COLUMN email;
ALTER TABLE users ADD COLUMN username text NOT NULL;
ALTER TABLE users ADD CONSTRAINT users_username_key UNIQUE (username);
ALTER TABLE users RENAME COLUMN password_hash TO pin_hash;
