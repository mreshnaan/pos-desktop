-- Companion to postgres/0013 -- see that file for why show_cashier_name's
-- default was wrong. SQLite has no ALTER COLUMN SET DEFAULT (would require
-- a full table rebuild), and no code path in this app ever relies on the
-- column-level default for a real insert (do_save_invoicing_settings and
-- pull_invoicing_settings both always bind every column explicitly), so
-- only the value normalization matters here, not the schema-level default.
UPDATE invoicing_settings SET show_cashier_name = 0 WHERE id = 'invoicing';
