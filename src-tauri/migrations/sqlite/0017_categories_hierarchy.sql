ALTER TABLE categories ADD COLUMN parent_id text REFERENCES categories(id);
