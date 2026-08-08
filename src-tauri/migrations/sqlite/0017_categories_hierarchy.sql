ALTER TABLE categories ADD COLUMN parent_id text REFERENCES categories(id);

CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id, ''), LOWER(name))
  WHERE active = 1;
