WITH yearling AS (
  SELECT badge_id FROM badges WHERE slug = 'yearling'
),
deactivated AS (
  SELECT DISTINCT bu.user_id
  FROM badges_users bu
  JOIN yearling USING (badge_id)
  WHERE NOT bu.active
),
removed AS (
  DELETE FROM badges_users bu
  USING yearling y
  WHERE bu.badge_id = y.badge_id
)
INSERT INTO badges_users (user_id, badge_id, active, created_at, updated_at)
SELECT u.user_id, y.badge_id, u.user_id NOT IN (SELECT user_id FROM deactivated), a.anniversary, a.anniversary
FROM yearling y
CROSS JOIN users u
CROSS JOIN LATERAL generate_series(1, EXTRACT(YEAR FROM age(now() AT TIME ZONE 'utc', u.created_at))::int) AS n
CROSS JOIN LATERAL (
  SELECT u.created_at + make_interval(years => n) AS anniversary,
         make_date(EXTRACT(YEAR FROM u.created_at)::int + n - 1, 1, 1)::timestamp AS year_start
) a
WHERE EXISTS (
    SELECT 1 FROM messages m
    WHERE m.user_id = u.user_id
      AND NOT m.deleted
      AND m.created_at >= a.year_start
      AND m.created_at < a.year_start + interval '1 year'
  )
  OR EXISTS (
    SELECT 1 FROM votes v
    WHERE v.user_id = u.user_id
      AND v.created_at >= a.year_start
      AND v.created_at < a.year_start + interval '1 year'
  );

UPDATE badges
SET description = 'Der Anwender ist ein weiteres Jahr registriert und hat im vorangegangenen Kalenderjahr Beiträge geschrieben oder abgestimmt.',
    updated_at = now() AT TIME ZONE 'utc'
WHERE slug = 'yearling';
