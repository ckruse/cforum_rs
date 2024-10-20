UPDATE users
SET avatar_file_name = split_part(avatar_file_name, '?', 1)
WHERE avatar_file_name LIKE '%?%';

UPDATE users
SET avatar_updated_at = NOW() AT TIME ZONE 'utc'
WHERE
  avatar_file_name IS NOT NULL
  AND avatar_updated_at IS NULL;
