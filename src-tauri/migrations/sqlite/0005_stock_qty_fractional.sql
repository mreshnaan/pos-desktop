-- Same rationale as postgres/0004_stock_qty_fractional.sql: stock_qty and
-- low_stock_threshold (products) and qty_delta (stock_movements) widen from
-- integer to real, so weight-based units can hold fractional quantities.
-- stock_value_cents stays integer cents, rounded from the now-fractional
-- stock_qty.
--
-- SQLite has no ALTER COLUMN TYPE and can't redefine a GENERATED column in
-- place, so rebuild both tables -- same pattern already used in
-- 0003_outbox_stock_delta.sql for the CHECK-constraint change. The
-- idx_products_sku unique index (0004_products_sku_unique.sql) is dropped
-- along with the old table and must be recreated on the new one.
CREATE TABLE products_new (
  id text PRIMARY KEY,
  name text NOT NULL,
  sku text NOT NULL,
  category_id text NOT NULL,
  unit text NOT NULL,
  cost_price_cents integer NOT NULL,
  retail_price_cents integer NOT NULL,
  wholesale_price_cents integer NOT NULL,
  stock_qty real NOT NULL DEFAULT 0,
  low_stock_threshold real NOT NULL DEFAULT 0,
  stock_value_cents integer GENERATED ALWAYS AS (CAST(ROUND(stock_qty * cost_price_cents) AS INTEGER)) STORED,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

INSERT INTO products_new (id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
                           wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at)
  SELECT id, name, sku, category_id, unit, cost_price_cents, retail_price_cents,
         wholesale_price_cents, stock_qty, low_stock_threshold, active, updated_at
  FROM products;

DROP TABLE products;
ALTER TABLE products_new RENAME TO products;
CREATE UNIQUE INDEX idx_products_sku ON products(sku);

CREATE TABLE stock_movements_new (
  id text PRIMARY KEY,
  product_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'purchase', 'adjustment')),
  qty_delta real NOT NULL,
  ref_id text,
  note text,
  date text NOT NULL,
  by text NOT NULL
);

INSERT INTO stock_movements_new (id, product_id, kind, qty_delta, ref_id, note, date, by)
  SELECT id, product_id, kind, qty_delta, ref_id, note, date, by
  FROM stock_movements;

DROP TABLE stock_movements;
ALTER TABLE stock_movements_new RENAME TO stock_movements;
