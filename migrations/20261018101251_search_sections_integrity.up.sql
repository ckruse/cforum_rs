ALTER TABLE search_sections ALTER COLUMN section_type TYPE varchar;

ALTER TABLE search_sections
  ADD CONSTRAINT search_sections_section_type_check CHECK (section_type IN ('forum', 'cites')),
  ADD CONSTRAINT search_sections_forum_check CHECK ((section_type = 'forum') = (forum_id IS NOT NULL));

CREATE UNIQUE INDEX search_sections_forum_id_idx ON search_sections (forum_id) WHERE forum_id IS NOT NULL;
CREATE UNIQUE INDEX search_sections_cites_idx ON search_sections (section_type) WHERE section_type = 'cites';
