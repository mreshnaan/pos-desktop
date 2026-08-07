-- 0012 defaulted show_cashier_name to true, unlike the other three new
-- show_* flags -- but no template rendered a cashier line before this
-- feature existed, so that default broke the "zero visual change on
-- upgrade" invariant the other three correctly preserve. This branch has
-- not shipped to any real installation yet, so it's safe to also correct
-- the one singleton row this dev/test database already has, not just the
-- schema default for future rows.
ALTER TABLE invoicing_settings ALTER COLUMN show_cashier_name SET DEFAULT false;
UPDATE invoicing_settings SET show_cashier_name = false WHERE id = 'invoicing';
