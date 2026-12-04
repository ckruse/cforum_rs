ALTER TABLE forums
  ADD COLUMN guest_access VARCHAR(20) NOT NULL DEFAULT 'none',
  ADD COLUMN user_access VARCHAR(20) NOT NULL DEFAULT 'none';

UPDATE forums
   SET guest_access = CASE standard_permission
                        WHEN 'read' THEN 'read'
                        WHEN 'answer' THEN 'answer'
                        WHEN 'write' THEN 'write'
                        ELSE 'none'
                      END,
       user_access = CASE standard_permission
                       WHEN 'read' THEN 'read'
                       WHEN 'known-read' THEN 'read'
                       WHEN 'answer' THEN 'answer'
                       WHEN 'write' THEN 'write'
                       WHEN 'known-write' THEN 'write'
                       ELSE 'none'
                     END;

ALTER TABLE forums DROP COLUMN standard_permission;

ALTER TABLE forums
  ADD CONSTRAINT forums_guest_access_check CHECK (guest_access IN ('none', 'read', 'answer', 'write')),
  ADD CONSTRAINT forums_user_access_check CHECK (user_access IN ('none', 'read', 'answer', 'write')),
  ADD CONSTRAINT forums_access_order_check
    CHECK (array_position(ARRAY['none', 'read', 'answer', 'write']::varchar[], user_access)
           >= array_position(ARRAY['none', 'read', 'answer', 'write']::varchar[], guest_access));

DELETE FROM forums_groups_permissions a
USING forums_groups_permissions b
WHERE a.group_id = b.group_id
  AND a.forum_id = b.forum_id
  AND a.forum_group_permission_id <> b.forum_group_permission_id
  AND (array_position(ARRAY['read', 'answer', 'write', 'moderate']::varchar[], a.permission),
       a.forum_group_permission_id)
      < (array_position(ARRAY['read', 'answer', 'write', 'moderate']::varchar[], b.permission),
         b.forum_group_permission_id);

DROP INDEX forums_groups_permissions_group_forum_permission_idx;

CREATE UNIQUE INDEX forums_groups_permissions_group_forum_idx
  ON forums_groups_permissions (group_id, forum_id);
