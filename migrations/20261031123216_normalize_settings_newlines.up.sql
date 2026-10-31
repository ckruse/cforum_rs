UPDATE settings
SET options = (
  SELECT jsonb_object_agg(
    key,
    CASE WHEN jsonb_typeof(value) = 'string'
      THEN to_jsonb(replace(replace(value #>> '{}', E'\r\n', E'\n'), E'\r', E'\n'))
      ELSE value
    END)
  FROM jsonb_each(options))
WHERE strpos(options::text, '\r') > 0;
