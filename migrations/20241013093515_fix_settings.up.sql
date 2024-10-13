UPDATE settings
SET options = jsonb_set(options, '{fold_read_nested}', to_jsonb(CASE options->>'fold_read_nested' WHEN 'true' THEN 'yes' ELSE 'no' END))
WHERE options->>'fold_read_nested' IN ('true', 'false');

UPDATE settings SET options = '{}' WHERE options IS NULL;

ALTER TABLE settings
  ALTER COLUMN options SET NOT NULL;
