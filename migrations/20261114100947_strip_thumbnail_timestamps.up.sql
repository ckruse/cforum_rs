UPDATE messages
SET thumbnail = regexp_replace(thumbnail, '\?[0-9]+$', '')
WHERE thumbnail ~ '\?[0-9]+$';
