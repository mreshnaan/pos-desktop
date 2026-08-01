CREATE TABLE summaries (
  date_key text PRIMARY KEY,
  sales_count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  net_cents integer NOT NULL DEFAULT 0,
  cost_cents integer NOT NULL DEFAULT 0,
  profit_cents integer NOT NULL DEFAULT 0,
  discount_cents integer NOT NULL DEFAULT 0,
  tax_cents integer NOT NULL DEFAULT 0
);

CREATE TABLE summary_by_cashier (
  date_key text NOT NULL,
  cashier_id text NOT NULL,
  count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, cashier_id)
);

CREATE TABLE summary_by_product (
  date_key text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, product_id)
);

-- No applied_to_summary column here -- Postgres-only push-path concern,
-- same reasoning as sales.applied_to_balance's own SQLite omission.
