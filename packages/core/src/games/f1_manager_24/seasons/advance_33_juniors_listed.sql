-- The season's list of juniors not old enough yet (Custom_SW_Juniors): temp._hidden holds the ones it keeps back.
INSERT INTO temp._hidden SELECT StaffID FROM s.Custom_SW_Juniors WHERE ReturnSeason > (SELECT v FROM temp._p WHERE k = 'to');
-- The season's dates replace the save's. Whoever it still keeps back is hidden again, unless the player's team holds,
-- has ever held or scouts them, or the game made them; a contract with any team keeps them out too (advance_38).
CREATE TABLE IF NOT EXISTS main.Custom_SW_Juniors (StaffID INTEGER PRIMARY KEY, ReturnSeason INTEGER NOT NULL);
UPDATE main.Custom_SW_Juniors AS m SET ReturnSeason = ss.ReturnSeason FROM s.Custom_SW_Juniors AS ss WHERE m.StaffID = ss.StaffID;
DROP TABLE IF EXISTS temp._yours;
CREATE TEMP TABLE _yours AS SELECT StaffID FROM temp._hidden WHERE StaffID IN
  (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType IN (0, 1, 3) AND TeamID = (SELECT team FROM temp._ctx)
   UNION SELECT StaffID FROM main.Staff_CareerHistory WHERE TeamID = (SELECT team FROM temp._ctx));
DELETE FROM temp._hidden WHERE StaffID IN (SELECT StaffID FROM temp._yours);
DELETE FROM temp._hidden WHERE StaffID IN (
  SELECT StaffID FROM main.Scouting WHERE TeamID = (SELECT team FROM temp._ctx)
  UNION SELECT StaffID FROM main.Scouting_Staff_Bookmark WHERE TeamID = (SELECT team FROM temp._ctx)
  UNION SELECT StaffID FROM main.Scouting_Staff_CommonData WHERE TeamID = (SELECT team FROM temp._ctx)
  UNION SELECT StaffID FROM main.Staff_BasicData WHERE IsGeneratedStaff = 1 AND DOB_ISO = '1970-01-01');
-- the row that keeps the game's own numbering above the ids of the seasons' people
INSERT OR IGNORE INTO main.Staff_BasicData (StaffID, FirstName, LastName, CountryID, DOB, DOB_ISO, Gender, IsGeneratedStaff, IsGeneratedForCustomTeam)
  SELECT StaffID, FirstName, LastName, CountryID, DOB, DOB_ISO, Gender, IsGeneratedStaff, IsGeneratedForCustomTeam
  FROM s.Staff_BasicData WHERE StaffID = 29999;
