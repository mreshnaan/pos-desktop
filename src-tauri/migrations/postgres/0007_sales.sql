CREATE TABLE sales (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  invoice_no text NOT NULL,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  customer_id uuid REFERENCES customers(id),
  customer_name text,
  invoice_discount_kind text CHECK (invoice_discount_kind IN ('percent', 'fixed')),
  invoice_discount_value double precision,
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct double precision,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  paid_cents integer NOT NULL,
  balance_cents integer NOT NULL,
  payment_method text NOT NULL CHECK (payment_method IN ('cash', 'card', 'credit')),
  status text NOT NULL CHECK (status IN ('paid', 'partial', 'credit')),
  cashier_id uuid NOT NULL REFERENCES users(id),
  date timestamptz NOT NULL,
  -- Server-side idempotency marker for the sale-triggered "balance_delta" push,
  -- mirroring payments.applied_to_balance exactly (see
  -- migrations/postgres/0006_customers.sql). A sale with balance_cents = 0
  -- never gets a balance_delta pushed at all, so this stays false forever for
  -- fully-paid sales -- that's expected, not a bug.
  applied_to_balance boolean NOT NULL DEFAULT false
);

CREATE TABLE sale_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  sale_id uuid NOT NULL REFERENCES sales(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_price_cents integer NOT NULL,
  unit_cost_cents integer NOT NULL,
  discount_kind text CHECK (discount_kind IN ('percent', 'fixed')),
  discount_value double precision
);

CREATE TABLE devices (
  code text PRIMARY KEY,
  claimed_at timestamptz NOT NULL DEFAULT now()
);

-- payments.sale_id has existed as a bare nullable uuid since
-- migrations/postgres/0006_customers.sql (no sales table existed yet to
-- reference). Now that it does, enforce the FK.
ALTER TABLE payments ADD CONSTRAINT payments_sale_id_fkey FOREIGN KEY (sale_id) REFERENCES sales(id);
