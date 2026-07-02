DELETE FROM groups_users a
USING groups_users b
WHERE a.group_id = b.group_id
  AND a.user_id = b.user_id
  AND a.group_user_id > b.group_user_id;

CREATE UNIQUE INDEX groups_users_group_id_user_id_idx ON groups_users (group_id, user_id);
CREATE INDEX groups_users_user_id_idx ON groups_users (user_id);

DELETE FROM forums_groups_permissions a
USING forums_groups_permissions b
WHERE a.group_id = b.group_id
  AND a.forum_id = b.forum_id
  AND a.permission = b.permission
  AND a.forum_group_permission_id > b.forum_group_permission_id;

DELETE FROM forums_groups_permissions WHERE permission NOT IN ('read', 'answer', 'write', 'moderate');

CREATE UNIQUE INDEX forums_groups_permissions_group_forum_permission_idx
  ON forums_groups_permissions (group_id, forum_id, permission);
CREATE INDEX forums_groups_permissions_forum_id_idx ON forums_groups_permissions (forum_id);

ALTER TABLE forums_groups_permissions
  ADD CONSTRAINT forums_groups_permissions_permission_check
  CHECK (permission IN ('read', 'answer', 'write', 'moderate'));
