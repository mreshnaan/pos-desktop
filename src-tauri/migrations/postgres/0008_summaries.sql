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
  date_key text NOT NULL REFERENCES summaries(date_key),
  cashier_id uuid NOT NULL REFERENCES users(id),
  count integer NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, cashier_id)
);

CREATE TABLE summary_by_product (
  date_key text NOT NULL REFERENCES summaries(date_key),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL DEFAULT 0,
  revenue_cents integer NOT NULL DEFAULT 0,
  PRIMARY KEY (date_key, product_id)
);

-- Server-side idempotency marker for the summary_delta push path, mirroring
-- sales.applied_to_balance exactly (see migrations/postgres/0007_sales.sql).
-- Every sale gets exactly one summary_delta outbox entry, so this is a valid
-- one-shot marker regardless of whether the sale also produced a
-- balance_delta (a fully-paid sale still affects the day's totals).
ALTER TABLE sales ADD COLUMN applied_to_summary boolean NOT NULL DEFAULT false;
