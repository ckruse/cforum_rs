ALTER TABLE badges ALTER COLUMN badge_id TYPE bigint;
ALTER TABLE badges_badge_groups ALTER COLUMN badge_id TYPE bigint;
ALTER SEQUENCE badges_badge_id_seq AS bigint;
