UPDATE invoicing_settings SET template = CASE template
  WHEN 'classic' THEN 'template1'
  WHEN 'formal' THEN 'template2'
  WHEN 'modern' THEN 'template3'
  ELSE template
END;
