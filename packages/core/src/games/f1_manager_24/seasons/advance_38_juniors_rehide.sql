-- Whoever the season still keeps back and the save has no use for (no contract) stays out of sight.
DROP TABLE IF EXISTS temp._hide;
CREATE TEMP TABLE _hide AS SELECT StaffID FROM temp._hidden
  WHERE StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType IN (0, 1, 3));
UPDATE main.Staff_GameData SET Retired = 1 WHERE StaffType = 0 AND StaffID IN (SELECT StaffID FROM temp._hide);
UPDATE main.Staff_DriverData SET HasSuperLicense = 0, HasRacedEnoughToJoinF1 = 0, AssignedCarNumber = NULL, FeederSeriesAssignedCarNumber = NULL
  WHERE StaffID IN (SELECT StaffID FROM temp._hide);
UPDATE main.Staff_BasicData AS m SET DOB = ss.DOB, DOB_ISO = ss.DOB_ISO
  FROM s.Staff_BasicData AS ss WHERE m.StaffID = ss.StaffID AND m.StaffID IN (SELECT StaffID FROM temp._hide);
UPDATE main.Staff_DriverNumbers SET CurrentHolder = NULL WHERE CurrentHolder IN (SELECT StaffID FROM temp._hide);
INSERT OR REPLACE INTO main.Custom_SW_Juniors (StaffID, ReturnSeason)
  SELECT StaffID, ReturnSeason FROM s.Custom_SW_Juniors WHERE StaffID IN (SELECT StaffID FROM temp._hide)
  AND StaffID IN (SELECT StaffID FROM main.Staff_GameData);
DROP TABLE temp._hide;
UPDATE main.Staff_GameData SET Retired = 0 WHERE StaffType = 0 AND StaffID IN (SELECT StaffID FROM temp._yours);
DROP TABLE temp._yours;
