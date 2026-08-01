-- SQLite has no ALTER TABLE support for modifying a CHECK constraint, so the
-- outbox table must be recreated again (same pattern as
-- 0003_outbox_stock_delta.sql and 0007_outbox_balance_delta.sql). do_commit_sale
-- (Task 2) enqueues a deliberately separate, small "summary_delta" op for the
-- summaries/summary_by_cashier/summary_by_product aggregate change (not a
-- full-row "upsert"), mirroring "stock_delta"/"balance_delta" exactly -- see
-- the Dashboard phase design spec and Task 2's brief.
CREATE TABLE outbox_new (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete', 'stock_delta', 'balance_delta', 'summary_delta')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

INSERT INTO outbox_new (id, table_name, op, entity_id, payload_json, client_updated_at)
  SELECT id, table_name, op, entity_id, payload_json, client_updated_at FROM outbox;

DROP TABLE outbox;
ALTER TABLE outbox_new RENAME TO outbox;
