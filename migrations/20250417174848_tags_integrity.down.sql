DROP TRIGGER messages__tags_count_update_trg ON messages;
DROP TRIGGER messages__tags_count_delete_trg ON messages;
DROP FUNCTION public.messages__tags_count();

CREATE OR REPLACE FUNCTION public.count_messages_tag_insert_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE tags SET num_messages = num_messages + 1 WHERE tag_id = NEW.tag_id;
  RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION public.count_messages_tag_delete_trigger() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE tags SET num_messages = num_messages - 1 WHERE tag_id = OLD.tag_id;
  RETURN NULL;
END;
$$;

DROP INDEX messages_tags_message_id_tag_id_idx;

UPDATE tags
SET num_messages = (SELECT COUNT(*) FROM messages_tags WHERE messages_tags.tag_id = tags.tag_id);
