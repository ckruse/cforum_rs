ALTER TABLE events
  DROP CONSTRAINT events_coordinates_check,
  DROP COLUMN longitude,
  DROP COLUMN latitude;
