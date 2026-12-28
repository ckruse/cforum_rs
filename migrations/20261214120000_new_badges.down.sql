DELETE FROM badges_users
WHERE badge_id IN (
  SELECT badge_id FROM badges
  WHERE slug IN ('rescuer', 'night_owl', 'early_bird', 'archaeologist', 'quick_draw', 'welcome_committee', 'regular', 'self_starter')
);

DELETE FROM badges
WHERE slug IN ('rescuer', 'night_owl', 'early_bird', 'archaeologist', 'quick_draw', 'welcome_committee', 'regular', 'self_starter');
