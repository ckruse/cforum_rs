DROP INDEX badges_badge_groups_badge_id_idx;
DROP INDEX badges_badge_groups_badge_group_id_badge_id_idx;

ALTER SEQUENCE badges_badge_groups_badges_badge_group_id_seq AS integer;
ALTER TABLE badges_badge_groups
  ALTER COLUMN badge_group_id TYPE integer,
  ALTER COLUMN badges_badge_group_id TYPE integer;

ALTER SEQUENCE badge_groups_badge_group_id_seq AS integer;
ALTER TABLE badge_groups ALTER COLUMN badge_group_id TYPE integer;

ALTER TABLE badges
  DROP CONSTRAINT badges_order_check,
  DROP CONSTRAINT badges_score_needed_check,
  DROP CONSTRAINT badges_badge_type_check;

ALTER TABLE badges ALTER COLUMN badge_type TYPE varchar(250);

DROP INDEX badges_users_user_id_idx;
DROP INDEX badges_users_badge_id_user_id_idx;
