DROP INDEX search_documents_forum_id_idx;
DROP INDEX search_documents_search_section_id_idx;

DELETE FROM search_sections WHERE in_deletion;

DROP INDEX search_sections_cites_idx;
CREATE UNIQUE INDEX search_sections_cites_idx ON search_sections (section_type) WHERE section_type = 'cites';

DROP INDEX search_sections_forum_id_idx;
CREATE UNIQUE INDEX search_sections_forum_id_idx ON search_sections (forum_id) WHERE forum_id IS NOT NULL;

DROP INDEX search_sections_name_idx;
ALTER TABLE search_sections ADD CONSTRAINT search_sections_name_key UNIQUE (name);

ALTER TABLE search_sections DROP COLUMN in_deletion;
