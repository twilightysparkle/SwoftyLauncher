-- A season without that list shows its juniors by not retiring them: whoever it newly lists as active and has never
-- raced in the save is brought out of hiding.
UPDATE main.Staff_GameData SET Retired = 0
  WHERE Retired = 1 AND StaffType = 0
  AND StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE Retired = 0)
  AND StaffID IN (SELECT StaffID FROM v.Staff_GameData WHERE Retired = 1)
  AND StaffID NOT IN (SELECT DriverID FROM main.Races_DriverStandings);
