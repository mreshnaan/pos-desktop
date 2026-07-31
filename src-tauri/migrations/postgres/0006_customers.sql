CREATE TABLE customers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  phone text NOT NULL,
  email text,
  address text,
  type text NOT NULL CHECK (type IN ('retail', 'wholesale')),
  balance_cents integer NOT NULL DEFAULT 0,
  notes text,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE payments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  sale_id uuid,
  amount_cents integer NOT NULL CHECK (amount_cents > 0),
  method text NOT NULL CHECK (method IN ('cash', 'card')),
  date timestamptz NOT NULL,
  received_by uuid NOT NULL REFERENCES users(id),
  applied_to_balance boolean NOT NULL DEFAULT false
);

CREATE TABLE ledger (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  customer_id uuid NOT NULL REFERENCES customers(id),
  kind text NOT NULL CHECK (kind IN ('sale', 'payment')),
  ref_id uuid NOT NULL,
  label text NOT NULL,
  amount_cents integer NOT NULL,
  date timestamptz NOT NULL
);
