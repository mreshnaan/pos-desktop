UPDATE invoicing_settings SET template = CASE template
  WHEN 'classic' THEN 'template1'
  WHEN 'formal' THEN 'template2'
  WHEN 'modern' THEN 'template3'
  ELSE template
END;

ALTER TABLE invoicing_settings DROP CONSTRAINT invoicing_settings_template_check;
ALTER TABLE invoicing_settings ADD CONSTRAINT invoicing_settings_template_check
  CHECK (template IN ('template1', 'template2', 'template3', 'template4', 'template5', 'template6', 'template7', 'template8', 'template9'));
