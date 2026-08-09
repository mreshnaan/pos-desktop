-- 0014's unique index can hard-fail sync for any two devices that create a
-- same-named category concurrently, wedging push/pull permanently (the
-- same wedge class as pull_categories' FK-ordering bug). Name uniqueness
-- is still enforced in application code (validate_name_unique in
-- categories.rs); this drops the hard DB-level constraint.
DROP INDEX IF EXISTS categories_name_unique_per_parent;
