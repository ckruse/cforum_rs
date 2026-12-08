UPDATE messages
SET flags = jsonb_set(flags, '{mentions}', (
  SELECT jsonb_agg(
           CASE WHEN jsonb_typeof(m) = 'array' AND jsonb_array_length(m) = 2
                THEN m || 'false'::jsonb
                ELSE m
           END ORDER BY ord)
  FROM jsonb_array_elements(flags->'mentions') WITH ORDINALITY AS e(m, ord)
))
WHERE jsonb_typeof(flags->'mentions') = 'array'
  AND EXISTS (
    SELECT 1 FROM jsonb_array_elements(flags->'mentions') m
    WHERE jsonb_typeof(m) = 'array' AND jsonb_array_length(m) = 2
  );
