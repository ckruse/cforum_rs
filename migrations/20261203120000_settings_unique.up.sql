DROP TRIGGER settings_unique_check_insert ON settings;
DROP TRIGGER settings_unique_check_update ON settings;
DROP FUNCTION settings_unique_check__insert();
DROP FUNCTION settings_unique_check__update();

DROP INDEX settings_forum_id_user_id_idx;
CREATE UNIQUE INDEX settings_forum_id_user_id_idx ON settings (forum_id, user_id) NULLS NOT DISTINCT;
