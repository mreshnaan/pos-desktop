CREATE TABLE products (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  sku text NOT NULL UNIQUE,
  category_id uuid NOT NULL REFERENCES categories(id),
  unit text NOT NULL,
  cost_price_cents integer NOT NULL,
  retail_price_cents integer NOT NULL,
  wholesale_price_cents integer NOT NULL,
  stock_qty integer NOT NULL DEFAULT 0,
  low_stock_threshold integer NOT NULL DEFAULT 0,
  stock_value_cents integer GENERATED ALWAYS AS (stock_qty * cost_price_cents) STORED,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE stock_movements (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  product_id uuid NOT NULL REFERENCES products(id),
  kind text NOT NULL CHECK (kind IN ('sale', 'purchase', 'adjustment')),
  qty_delta integer NOT NULL,
  ref_id uuid,
  note text,
  date timestamptz NOT NULL,
  by uuid NOT NULL REFERENCES users(id)
);
