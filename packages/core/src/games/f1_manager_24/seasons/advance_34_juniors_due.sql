-- Juniors the save still has waiting (Custom_SW_Juniors) come out when due, or when the season lists them as active.
CREATE TABLE IF NOT EXISTS main.Custom_SW_Juniors (StaffID INTEGER PRIMARY KEY, ReturnSeason INTEGER NOT NULL);
UPDATE main.Staff_GameData SET Retired = 0 WHERE StaffID IN (
  SELECT StaffID FROM main.Custom_SW_Juniors WHERE ReturnSeason <= (SELECT v FROM temp._p WHERE k = 'to')
  OR StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE Retired = 0));
DELETE FROM main.Custom_SW_Juniors WHERE ReturnSeason <= (SELECT v FROM temp._p WHERE k = 'to')
  OR StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE Retired = 0);
