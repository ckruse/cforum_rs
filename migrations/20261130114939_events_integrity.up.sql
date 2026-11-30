ALTER TABLE events ALTER COLUMN event_id TYPE bigint;
ALTER SEQUENCE events_event_id_seq AS bigint;

ALTER TABLE attendees
  ALTER COLUMN attendee_id TYPE bigint,
  ALTER COLUMN event_id TYPE bigint;
ALTER SEQUENCE attendees_attendee_id_seq AS bigint;

ALTER TABLE attendees
  DROP CONSTRAINT attendees_event_id_fkey,
  ADD CONSTRAINT attendees_event_id_fkey FOREIGN KEY (event_id) REFERENCES events(event_id) ON DELETE CASCADE;

ALTER TABLE events ADD CONSTRAINT events_dates_check CHECK (end_date >= start_date);
