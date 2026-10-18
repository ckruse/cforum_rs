ALTER TABLE search_sections ADD COLUMN in_deletion boolean NOT NULL DEFAULT false;

ALTER TABLE search_sections DROP CONSTRAINT search_sections_name_key;
CREATE UNIQUE INDEX search_sections_name_idx ON search_sections (name) WHERE NOT in_deletion;

DROP INDEX search_sections_forum_id_idx;
CREATE UNIQUE INDEX search_sections_forum_id_idx ON search_sections (forum_id) WHERE forum_id IS NOT NULL AND NOT in_deletion;

DROP INDEX search_sections_cites_idx;
CREATE UNIQUE INDEX search_sections_cites_idx ON search_sections (section_type) WHERE section_type = 'cites' AND NOT in_deletion;

CREATE INDEX search_documents_search_section_id_idx ON search_documents (search_section_id);
CREATE INDEX search_documents_forum_id_idx ON search_documents (forum_id);
