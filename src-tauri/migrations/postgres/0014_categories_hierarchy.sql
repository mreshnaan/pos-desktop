ALTER TABLE categories
  ADD COLUMN parent_id uuid REFERENCES categories(id) DEFERRABLE INITIALLY DEFERRED;

CREATE UNIQUE INDEX categories_name_unique_per_parent
  ON categories (COALESCE(parent_id::text, ''), LOWER(name))
  WHERE active = true;
