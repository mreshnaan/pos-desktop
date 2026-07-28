CREATE TABLE categories (
  id text PRIMARY KEY,
  name text NOT NULL,
  sort_order integer NOT NULL DEFAULT 0,
  active integer NOT NULL DEFAULT 1,
  updated_at text NOT NULL
);

CREATE TABLE outbox (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

CREATE TABLE sync_state (
  key text PRIMARY KEY,
  value text NOT NULL
);
