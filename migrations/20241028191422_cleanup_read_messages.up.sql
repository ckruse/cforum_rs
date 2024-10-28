DELETE FROM read_messages r
USING messages m
INNER JOIN threads t ON t.thread_id = m.thread_id
WHERE
  r.message_id = m.message_id
  AND t.archived;
