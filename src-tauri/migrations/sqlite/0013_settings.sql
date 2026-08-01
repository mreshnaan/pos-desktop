CREATE TABLE business_settings (
  id text PRIMARY KEY,
  name text NOT NULL,
  address text,
  phone text,
  logo_data_url text,
  footer_note text,
  updated_at text NOT NULL
);

CREATE TABLE invoicing_settings (
  id text PRIMARY KEY,
  template text NOT NULL,
  prefix text NOT NULL,
  tax_enabled integer NOT NULL DEFAULT 0,
  tax_rate_pct real NOT NULL DEFAULT 0,
  currency text NOT NULL DEFAULT 'LKR',
  updated_at text NOT NULL
);
