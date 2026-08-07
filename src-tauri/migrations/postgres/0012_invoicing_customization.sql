ALTER TABLE invoicing_settings ADD COLUMN accent_color text NOT NULL DEFAULT '#000000';
ALTER TABLE invoicing_settings ADD COLUMN font_family text NOT NULL DEFAULT 'sans' CHECK (font_family IN ('sans', 'serif'));
ALTER TABLE invoicing_settings ADD COLUMN show_business_contact boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_footer_note boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_tax_breakdown boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings ADD COLUMN show_cashier_name boolean NOT NULL DEFAULT true;
ALTER TABLE invoicing_settings DROP CONSTRAINT invoicing_settings_template_check;
ALTER TABLE invoicing_settings ADD CONSTRAINT invoicing_settings_template_check CHECK (template IN ('classic', 'modern', 'formal'));
