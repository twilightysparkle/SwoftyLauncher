-- The season's own people who carry the generated flag (it is what shows their face) are not ones the game made: the
-- save's age trigger (SW_GeneratedStaffAge_OnDay) leaves alone whoever this table holds.
INSERT OR IGNORE INTO main.Custom_SW_SeasonStaff (StaffID)
  SELECT m.StaffID FROM main.Staff_BasicData m JOIN s.Staff_BasicData ss ON ss.StaffID = m.StaffID
  WHERE m.IsGeneratedStaff = 1 AND ss.IsGeneratedStaff = 1;
