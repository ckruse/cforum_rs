DROP INDEX search_sections_cites_idx;
DROP INDEX search_sections_forum_id_idx;

ALTER TABLE search_sections
  DROP CONSTRAINT search_sections_forum_check,
  DROP CONSTRAINT search_sections_section_type_check;

ALTER TABLE search_sections ALTER COLUMN section_type TYPE varchar(255);
