-- 0017's unique index can panic app startup on any install with
-- pre-existing duplicate category names (categories had no uniqueness
-- constraint before this branch). Name uniqueness is still enforced in
-- application code (validate_name_unique in categories.rs); this drops
-- the hard DB-level constraint so it can never block a migration or a
-- multi-device sync.
DROP INDEX IF EXISTS categories_name_unique_per_parent;
