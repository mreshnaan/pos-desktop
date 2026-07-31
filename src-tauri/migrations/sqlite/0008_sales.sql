CREATE TABLE sales (
  id text PRIMARY KEY,
  invoice_no text NOT NULL,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  customer_id text,
  customer_name text,
  invoice_discount_kind text,
  invoice_discount_value real,
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct real,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  paid_cents integer NOT NULL,
  balance_cents integer NOT NULL,
  payment_method text NOT NULL,
  status text NOT NULL,
  cashier_id text NOT NULL,
  date text NOT NULL
);

CREATE TABLE sale_lines (
  id text PRIMARY KEY,
  sale_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_price_cents integer NOT NULL,
  unit_cost_cents integer NOT NULL,
  discount_kind text,
  discount_value real
);

-- No applied_to_balance column here -- Postgres-only push-path concern,
-- same reasoning as stock_movements.applied_to_stock and
-- payments.applied_to_balance (see migrations/postgres/0003 and 0006).
CREATE TABLE devices (
  code text PRIMARY KEY,
  claimed_at text NOT NULL
);
