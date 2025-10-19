ALTER SEQUENCE badges_badge_id_seq AS integer;
ALTER TABLE badges_badge_groups ALTER COLUMN badge_id TYPE integer;
ALTER TABLE badges ALTER COLUMN badge_id TYPE integer;
