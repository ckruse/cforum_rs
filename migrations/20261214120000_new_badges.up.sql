INSERT INTO badges (name, description, slug, badge_medal_type, badge_type, created_at, updated_at)
VALUES
  ('Retter in der Not', 'Erste Antwort auf eine Frage, die seit über 24 Stunden unbeantwortet war.', 'rescuer', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Nachteule', '10 Beiträge zwischen 0 und 4 Uhr nachts geschrieben.', 'night_owl', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Frühaufsteher', '10 Beiträge zwischen 5 und 7 Uhr morgens geschrieben.', 'early_bird', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Archäologe', 'Hilfreiche Antwort in einem Thread, der seit mindestens einer Woche geruht hat.', 'archaeologist', 'silver', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Schnellschuss', 'Akzeptierte Antwort, geschrieben innerhalb von 15 Minuten nach der Frage.', 'quick_draw', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Willkommenskomitee', 'Erste, positiv bewertete Antwort auf den allerersten Beitrag eines neuen Mitglieds.', 'welcome_committee', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Stammgast', 'An 30 aufeinanderfolgenden Tagen mindestens einen Beitrag geschrieben.', 'regular', 'silver', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc'),
  ('Selbst ist der Mensch', 'Die eigene Frage selbst beantwortet, und die Antwort wurde akzeptiert oder positiv bewertet.', 'self_starter', 'bronze', 'custom', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
ON CONFLICT (slug) DO NOTHING;
