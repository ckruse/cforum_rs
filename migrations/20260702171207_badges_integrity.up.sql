CREATE INDEX badges_users_badge_id_user_id_idx ON badges_users (badge_id, user_id);
CREATE INDEX badges_users_user_id_idx ON badges_users (user_id);

UPDATE badges
SET badge_type = 'custom'
WHERE badge_type NOT IN (
  'upvote', 'downvote', 'retag', 'create_tag', 'create_tag_synonym',
  'edit_question', 'edit_answer', 'moderator_tools', 'seo_profi', 'custom'
);

ALTER TABLE badges ALTER COLUMN badge_type TYPE varchar;

ALTER TABLE badges
  ADD CONSTRAINT badges_badge_type_check
  CHECK (badge_type IN (
    'upvote', 'downvote', 'retag', 'create_tag', 'create_tag_synonym',
    'edit_question', 'edit_answer', 'moderator_tools', 'seo_profi', 'custom'
  ));

UPDATE badges SET score_needed = NULL WHERE score_needed < 0;
UPDATE badges SET "order" = 0 WHERE "order" < 0;

ALTER TABLE badges
  ADD CONSTRAINT badges_score_needed_check CHECK (score_needed IS NULL OR score_needed >= 0),
  ADD CONSTRAINT badges_order_check CHECK ("order" >= 0);

ALTER TABLE badge_groups ALTER COLUMN badge_group_id TYPE bigint;
ALTER SEQUENCE badge_groups_badge_group_id_seq AS bigint;

ALTER TABLE badges_badge_groups
  ALTER COLUMN badges_badge_group_id TYPE bigint,
  ALTER COLUMN badge_group_id TYPE bigint;
ALTER SEQUENCE badges_badge_groups_badges_badge_group_id_seq AS bigint;

DELETE FROM badges_badge_groups a
USING badges_badge_groups b
WHERE a.badge_group_id = b.badge_group_id
  AND a.badge_id = b.badge_id
  AND a.badges_badge_group_id > b.badges_badge_group_id;

CREATE UNIQUE INDEX badges_badge_groups_badge_group_id_badge_id_idx ON badges_badge_groups (badge_group_id, badge_id);
CREATE INDEX badges_badge_groups_badge_id_idx ON badges_badge_groups (badge_id);
