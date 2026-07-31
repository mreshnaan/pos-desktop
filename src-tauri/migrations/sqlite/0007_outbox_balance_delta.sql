-- SQLite has no ALTER TABLE support for modifying a CHECK constraint, so the
-- outbox table must be recreated again (same pattern as
-- 0003_outbox_stock_delta.sql). Task 4's receive_payment enqueues a
-- deliberately separate, small "balance_delta" op for the customers-table
-- balance change (not a full-row "upsert"), mirroring Phase 2a's
-- "stock_delta" op exactly -- see the Phase 2b design spec §4 and Task 4's
-- brief.
CREATE TABLE outbox_new (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete', 'stock_delta', 'balance_delta')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

INSERT INTO outbox_new (id, table_name, op, entity_id, payload_json, client_updated_at)
  SELECT id, table_name, op, entity_id, payload_json, client_updated_at FROM outbox;

DROP TABLE outbox;
ALTER TABLE outbox_new RENAME TO outbox;
