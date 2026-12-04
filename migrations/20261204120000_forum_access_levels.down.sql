DROP INDEX forums_groups_permissions_group_forum_idx;

CREATE UNIQUE INDEX forums_groups_permissions_group_forum_permission_idx
  ON forums_groups_permissions (group_id, forum_id, permission);

ALTER TABLE forums ADD COLUMN standard_permission VARCHAR(50) NOT NULL DEFAULT 'private';

UPDATE forums
   SET standard_permission = CASE
                               WHEN guest_access = 'none' AND user_access = 'none' THEN 'private'
                               WHEN guest_access = 'none' AND user_access = 'read' THEN 'known-read'
                               WHEN guest_access = 'none' THEN 'known-write'
                               ELSE guest_access
                             END;

ALTER TABLE forums
  DROP CONSTRAINT forums_access_order_check,
  DROP CONSTRAINT forums_user_access_check,
  DROP CONSTRAINT forums_guest_access_check,
  DROP COLUMN user_access,
  DROP COLUMN guest_access;
