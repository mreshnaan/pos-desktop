CREATE TABLE suppliers (
  id text PRIMARY KEY,
  name text NOT NULL,
  phone text,
  address text,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE purchases (
  id text PRIMARY KEY,
  supplier_id text,
  supplier_name text,
  total_cents integer NOT NULL,
  date text NOT NULL,
  created_by text NOT NULL
);

CREATE TABLE purchase_lines (
  id text PRIMARY KEY,
  purchase_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_cost_cents integer NOT NULL
);
