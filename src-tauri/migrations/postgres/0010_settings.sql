CREATE TABLE business_settings (
  id text PRIMARY KEY,
  name text NOT NULL,
  address text,
  phone text,
  logo_data_url text,
  footer_note text,
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE invoicing_settings (
  id text PRIMARY KEY,
  template text NOT NULL CHECK (template IN ('classic', 'modern')),
  prefix text NOT NULL,
  tax_enabled boolean NOT NULL DEFAULT false,
  tax_rate_pct double precision NOT NULL DEFAULT 0,
  currency text NOT NULL DEFAULT 'LKR',
  updated_at timestamptz NOT NULL DEFAULT now()
);
