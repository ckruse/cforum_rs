CREATE INDEX priv_messages_owner_id_unread_idx
    ON priv_messages (owner_id) WHERE NOT is_read;
CREATE INDEX notifications_recipient_id_unread_idx
    ON notifications (recipient_id) WHERE NOT is_read;
