-- Postgres already has `sku text NOT NULL UNIQUE` (see migrations/postgres/0002_products.sql),
-- but the local SQLite schema never enforced it. Without this, a second local
-- create with a colliding SKU succeeds locally, then fails permanently on
-- push (Postgres UNIQUE violation), wedging the whole outbox forever, since
-- do_drain_and_push stops at the first failure by design. SQLite can add a
-- UNIQUE constraint via a plain CREATE UNIQUE INDEX -- no table rebuild
-- needed, unlike the CHECK-constraint case handled in 0003.
CREATE UNIQUE INDEX idx_products_sku ON products(sku);
