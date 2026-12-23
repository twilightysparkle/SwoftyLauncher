-- People are matched by StaffID unless the save holds someone else under it (the game numbers the staff it
-- generates from where the first season ended). temp._renum says which ids of s move to which id.
-- A career just started (a row in temp._new_career) only makes room: nobody is matched to a twin elsewhere, and of
-- the season's people only those the Volta lacks move, from any id held under another name.
-- A name is compared without the form it is written in (plain text, or a key with or without _sw). The same name is the
-- same person only with the same birth date, or the same nationality where a date is missing.
CREATE TEMP TABLE IF NOT EXISTS _new_career (x INTEGER);
DROP TABLE IF EXISTS temp._renum;
DROP TABLE IF EXISTS temp._renum_v;
DROP TABLE IF EXISTS temp._other;
DROP TABLE IF EXISTS temp._names_m;
DROP TABLE IF EXISTS temp._names_s;
DROP TABLE IF EXISTS temp._names_v;
CREATE TEMP TABLE _names_m AS SELECT StaffID, lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(FirstName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) || ' ' ||
  lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(LastName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) AS name, DOB_ISO, CountryID,
  IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS undated, IsGeneratedStaff = 1 AND IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS made
  FROM main.Staff_BasicData;
CREATE TEMP TABLE _names_s AS SELECT StaffID, lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(FirstName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) || ' ' ||
  lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(LastName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) AS name, DOB_ISO, CountryID,
  IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS undated, IsGeneratedStaff = 1 AND IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS made
  FROM s.Staff_BasicData;
CREATE TEMP TABLE _names_v AS SELECT StaffID, lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(FirstName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) || ' ' ||
  lower(rtrim(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(LastName, '[STRING_LITERAL:Value=|', ''), '|]', ''), '[StaffName_Forename_Male_', ''), '[StaffName_Forename_Female_', ''), '[StaffName_Surname_', ''), '_sw]', ''), ']', ''), ' ', ''), '-', ''), '''', ''), '_', ''), '0123456789')) AS name, DOB_ISO, CountryID,
  IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS undated, IsGeneratedStaff = 1 AND IFNULL(DOB_ISO, '1970-01-01') = '1970-01-01' AS made
  FROM v.Staff_BasicData;
CREATE INDEX temp._names_m_id ON _names_m (StaffID);
CREATE INDEX temp._names_m_name ON _names_m (name);
CREATE INDEX temp._names_v_id ON _names_v (StaffID);
CREATE TEMP TABLE _renum (old INTEGER PRIMARY KEY, new INTEGER UNIQUE);
CREATE TEMP TABLE _other AS
  SELECT p.StaffID,
    (SELECT min(t.StaffID) FROM temp._names_m t
      WHERE t.name = p.name AND NOT t.made AND NOT EXISTS (SELECT 1 FROM temp._new_career)
      AND CASE WHEN p.undated OR t.undated THEN t.CountryID IS p.CountryID ELSE t.DOB_ISO = p.DOB_ISO END) AS twin,
    m.StaffID IS NOT NULL AS taken
  FROM temp._names_s p
  LEFT JOIN temp._names_m m ON m.StaffID = p.StaffID
  LEFT JOIN temp._names_v o ON o.StaffID = p.StaffID
  WHERE m.StaffID IS NULL OR NOT (
    (m.name = p.name AND NOT (m.made AND NOT p.made))
    OR (m.DOB_ISO IS p.DOB_ISO AND NOT p.undated AND NOT EXISTS (SELECT 1 FROM temp._new_career))
    OR o.name IS m.name)
    AND (o.StaffID IS NULL OR NOT EXISTS (SELECT 1 FROM temp._new_career));
INSERT OR IGNORE INTO _renum SELECT StaffID, twin FROM temp._other
  WHERE twin <> StaffID AND twin NOT IN (SELECT StaffID FROM s.Staff_BasicData WHERE StaffID NOT IN (SELECT StaffID FROM temp._other));
INSERT INTO _renum
  SELECT StaffID, row_number() OVER (ORDER BY StaffID) + (SELECT max(x) FROM (
    SELECT max(StaffID) AS x FROM main.Staff_BasicData UNION ALL SELECT max(StaffID) FROM s.Staff_BasicData
    UNION ALL SELECT max(StaffID) FROM v.Staff_BasicData))
  FROM temp._other WHERE taken AND StaffID NOT IN (SELECT old FROM temp._renum);
CREATE TEMP TABLE _renum_v AS SELECT r.old, r.new FROM temp._renum r
  JOIN temp._names_s p ON p.StaffID = r.old JOIN temp._names_v o ON o.StaffID = r.old
  WHERE o.name = p.name;
DROP TABLE temp._other;
DROP TABLE temp._names_m;
DROP TABLE temp._names_s;
DROP TABLE temp._names_v;
