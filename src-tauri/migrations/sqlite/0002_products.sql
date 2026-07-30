CREATE TABLE products (
  id text PRIMARY KEY,
  name text NOT NULL,
  sku text NOT NULL,
  category_id text NOT NULL,
  unit text NOT NULL,
  cost_price_cents integer NOT NULL,
  retail_price_cents integer NOT NULL,
  wholesale_price_cents integer NOT NULL,
  stock_qty integer NOT NULL DEFAULT 0,
  low_stock_threshold integer NOT NULL DEFAULT 0,
  stock_value_cents integer GENERATED ALWAYS AS (stock_qty * cost_price_cents) STORED,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE stock_movements (
  id text PRIMARY KEY,
  product_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'purchase', 'adjustment')),
  qty_delta integer NOT NULL,
  ref_id text,
  note text,
  date text NOT NULL,
  by text NOT NULL
);
