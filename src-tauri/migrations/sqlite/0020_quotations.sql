CREATE TABLE quotations (
  id text PRIMARY KEY,
  quote_no text NOT NULL,
  customer_id text,
  customer_name text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct real,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  status text NOT NULL CHECK (status IN ('open', 'converted')) DEFAULT 'open',
  expires_at text NOT NULL,
  converted_sale_id text,
  created_by text NOT NULL,
  date text NOT NULL,
  updated_at text NOT NULL
);

CREATE TABLE quotation_lines (
  id text PRIMARY KEY,
  quotation_id text NOT NULL,
  product_id text NOT NULL,
  name text NOT NULL,
  qty real NOT NULL,
  unit_price_cents integer NOT NULL,
  discount_kind text,
  discount_value real
);
