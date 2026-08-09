CREATE TABLE quotations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  quote_no text NOT NULL,
  customer_id uuid REFERENCES customers(id),
  customer_name text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  subtotal_cents integer NOT NULL,
  line_discount_cents integer NOT NULL,
  invoice_discount_cents integer NOT NULL,
  discount_total_cents integer NOT NULL,
  tax_rate_pct double precision,
  tax_cents integer NOT NULL,
  grand_total_cents integer NOT NULL,
  status text NOT NULL CHECK (status IN ('open', 'converted')) DEFAULT 'open',
  expires_at timestamptz NOT NULL,
  converted_sale_id uuid REFERENCES sales(id) DEFERRABLE INITIALLY DEFERRED,
  created_by uuid NOT NULL REFERENCES users(id),
  date timestamptz NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE quotation_lines (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  quotation_id uuid NOT NULL REFERENCES quotations(id),
  product_id uuid NOT NULL REFERENCES products(id),
  name text NOT NULL,
  qty double precision NOT NULL,
  unit_price_cents integer NOT NULL,
  discount_kind text CHECK (discount_kind IN ('percent', 'fixed')),
  discount_value double precision
);
