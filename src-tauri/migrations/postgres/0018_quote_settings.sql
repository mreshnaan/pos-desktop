ALTER TABLE invoicing_settings ADD COLUMN quote_prefix text NOT NULL DEFAULT 'QUO';
ALTER TABLE invoicing_settings ADD COLUMN quote_validity_days integer NOT NULL DEFAULT 14;
