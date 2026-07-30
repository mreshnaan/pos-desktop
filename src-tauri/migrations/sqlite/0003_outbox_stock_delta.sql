-- SQLite has no ALTER TABLE support for modifying a CHECK constraint, so the
-- outbox table must be recreated. 0001_init.sql's `op IN ('upsert', 'delete')`
-- predates Task 5's adjust_stock design: the products-table stock change is
-- deliberately enqueued as a separate, small "stock_delta" op (not a full-row
-- "upsert"), so a later sync-push task can dispatch on (table_name, op) to do
-- a commutative `stock_qty = stock_qty + delta` increment in Postgres instead
-- of an upsert -- see the Phase 2a design spec §4 and Task 5's brief.
CREATE TABLE outbox_new (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete', 'stock_delta')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

INSERT INTO outbox_new (id, table_name, op, entity_id, payload_json, client_updated_at)
  SELECT id, table_name, op, entity_id, payload_json, client_updated_at FROM outbox;

DROP TABLE outbox;
ALTER TABLE outbox_new RENAME TO outbox;
