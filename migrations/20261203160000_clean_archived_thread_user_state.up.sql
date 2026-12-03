DELETE FROM subscriptions
WHERE message_id IN (
  SELECT messages.message_id
  FROM messages
  INNER JOIN threads USING (thread_id)
  WHERE threads.archived
);

DELETE FROM opened_closed_threads WHERE thread_id IN (SELECT thread_id FROM threads WHERE archived);

DELETE FROM invisible_threads WHERE thread_id IN (SELECT thread_id FROM threads WHERE archived);
