CREATE TABLE customers (
  id text PRIMARY KEY,
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE payments (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  sale_id text,
  amount_cents integer NOT NULL,
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date text NOT NULL,
  received_by text NOT NULL
);

CREATE TABLE ledger (
  id text PRIMARY KEY,
  customer_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id text NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date text NOT NULL
);
