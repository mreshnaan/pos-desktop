-- SQLite has no ALTER TABLE support for modifying a CHECK constraint, so the
-- outbox table must be recreated again (same pattern as
-- 0003_outbox_stock_delta.sql, 0007_outbox_balance_delta.sql, and
-- 0010_outbox_summary_delta.sql). do_convert_quotation_to_sale (Task 2)
-- enqueues a "convert" op when a quotation is turned into a sale -- a status
-- flip plus converted_sale_id, not a full-row "upsert" -- see Task 2's brief.
CREATE TABLE outbox_new (
  id integer PRIMARY KEY AUTOINCREMENT,
  table_name text NOT NULL,
  op text NOT NULL CHECK (op IN ('upsert', 'delete', 'stock_delta', 'balance_delta', 'summary_delta', 'convert')),
  entity_id text NOT NULL,
  payload_json text NOT NULL,
  client_updated_at text NOT NULL
);

INSERT INTO outbox_new (id, table_name, op, entity_id, payload_json, client_updated_at)
  SELECT id, table_name, op, entity_id, payload_json, client_updated_at FROM outbox;

DROP TABLE outbox;
ALTER TABLE outbox_new RENAME TO outbox;
