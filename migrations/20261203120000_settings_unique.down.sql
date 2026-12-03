DROP INDEX settings_forum_id_user_id_idx;
CREATE UNIQUE INDEX settings_forum_id_user_id_idx ON settings (forum_id, user_id);

CREATE FUNCTION settings_unique_check__insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
      DECLARE
        global_id BIGINT;
      BEGIN
        IF NEW.user_id IS NOT NULL AND NEW.forum_id IS NULL THEN
          IF NEW.user_id IN (
              SELECT user_id FROM settings WHERE user_id = NEW.user_id AND forum_id IS NULL
            ) THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        IF NEW.user_id IS NULL AND NEW.forum_id IS NOT NULL THEN
          IF NEW.forum_id IN (
              SELECT forum_id FROM settings WHERE forum_id = NEW.forum_id AND user_id IS NULL
            ) THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        IF NEW.user_id IS NULL AND NEW.forum_id IS NULL THEN
          SELECT setting_id FROM settings WHERE forum_id IS NULL AND user_id IS NULL INTO global_id;

          IF global_id IS NOT NULL THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        RETURN NEW;
      END;
      $$;

CREATE FUNCTION settings_unique_check__update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
      DECLARE
        global_id BIGINT;
      BEGIN
        IF NEW.user_id IS NOT NULL AND NEW.forum_id IS NULL AND NEW.user_id != OLD.user_id THEN
          IF NEW.user_id IN (
              SELECT user_id FROM settings WHERE user_id = NEW.user_id AND forum_id IS NULL
            ) THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        IF NEW.user_id IS NULL AND NEW.forum_id IS NOT NULL AND NEW.forum_id != OLD.forum_id THEN
          IF NEW.forum_id IN (
              SELECT forum_id FROM settings WHERE forum_id = NEW.forum_id AND user_id IS NULL
            ) THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        IF NEW.user_id IS NULL AND NEW.forum_id IS NULL THEN
          SELECT setting_id FROM settings WHERE forum_id IS NULL AND user_id IS NULL INTO global_id;

          IF global_id IS NOT NULL AND global_id != NEW.setting_id THEN
            RAISE EXCEPTION 'Uniqueness violation on column id (%)', NEW.setting_id;
          END IF;
        END IF;

        RETURN NEW;
      END;
      $$;

CREATE TRIGGER settings_unique_check_insert BEFORE INSERT ON settings FOR EACH ROW EXECUTE FUNCTION settings_unique_check__insert();
CREATE TRIGGER settings_unique_check_update BEFORE UPDATE ON settings FOR EACH ROW EXECUTE FUNCTION settings_unique_check__update();
