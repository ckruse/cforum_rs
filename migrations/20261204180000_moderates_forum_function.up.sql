CREATE FUNCTION moderates_forum(p_user_id bigint, p_forum_id bigint) RETURNS boolean
    LANGUAGE sql STABLE
    AS $$
  SELECT EXISTS (SELECT 1 FROM users u WHERE u.user_id = p_user_id AND u.admin)
    OR EXISTS (SELECT 1
                 FROM groups_users gu
                 JOIN forums_groups_permissions p USING (group_id)
                WHERE gu.user_id = p_user_id AND p.forum_id = p_forum_id AND p.permission = 'moderate')
    OR (EXISTS (SELECT 1
                  FROM badges_users bu
                  JOIN badges b USING (badge_id)
                 WHERE bu.user_id = p_user_id AND bu.active AND b.badge_type = 'moderator_tools')
        AND (EXISTS (SELECT 1 FROM forums f WHERE f.forum_id = p_forum_id AND f.user_access = 'write')
             OR EXISTS (SELECT 1
                          FROM groups_users gu
                          JOIN forums_groups_permissions p USING (group_id)
                         WHERE gu.user_id = p_user_id AND p.forum_id = p_forum_id
                           AND p.permission IN ('write', 'moderate'))))
$$;
