CREATE INDEX threads_forum_id_created_at_active_idx
    ON threads (forum_id, created_at) WHERE NOT deleted;
