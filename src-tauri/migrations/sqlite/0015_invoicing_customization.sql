ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans';
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown integer NOT NULL DEFAULT 1;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name integer NOT NULL DEFAULT 1;
