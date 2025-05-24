CREATE INDEX priv_messages_owner_id_thread_id_idx
    ON priv_messages (owner_id, thread_id);
