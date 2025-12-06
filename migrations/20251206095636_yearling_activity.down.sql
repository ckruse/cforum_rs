UPDATE badges
SET description = 'Der Anwender ist ein Jahr registriert.',
    updated_at = now() AT TIME ZONE 'utc'
WHERE slug = 'yearling';
