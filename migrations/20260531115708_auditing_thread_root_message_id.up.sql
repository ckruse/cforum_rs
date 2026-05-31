UPDATE auditing
SET contents = jsonb_set(
      contents::jsonb,
      '{message_id}',
      to_jsonb((SELECT MIN((m->>'message_id')::bigint) FROM json_array_elements(contents->'messages') m))
    )::json
WHERE relation = 'threads'
  AND contents->>'message_id' IS NULL
  AND json_typeof(contents->'messages') = 'array'
  AND json_array_length(contents->'messages') > 0;
