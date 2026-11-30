ALTER TABLE events DROP CONSTRAINT events_dates_check;

ALTER TABLE attendees
  DROP CONSTRAINT attendees_event_id_fkey,
  ADD CONSTRAINT attendees_event_id_fkey FOREIGN KEY (event_id) REFERENCES events(event_id);

ALTER SEQUENCE attendees_attendee_id_seq AS integer;
ALTER TABLE attendees
  ALTER COLUMN event_id TYPE integer,
  ALTER COLUMN attendee_id TYPE integer;

ALTER SEQUENCE events_event_id_seq AS integer;
ALTER TABLE events ALTER COLUMN event_id TYPE integer;
