ALTER TABLE users ADD COLUMN username text;
ALTER TABLE users ADD COLUMN pin_hash text;
CREATE UNIQUE INDEX idx_users_username ON users(username);
