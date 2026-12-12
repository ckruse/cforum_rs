CREATE INDEX messages_tags_message_id_idx ON messages_tags (message_id);
CREATE INDEX priv_messages_owner_id_idx ON priv_messages (owner_id);
CREATE INDEX settings_forum_id_idx ON settings (forum_id);
CREATE INDEX tag_synonyms_synonym_idx ON tag_synonyms (synonym);
