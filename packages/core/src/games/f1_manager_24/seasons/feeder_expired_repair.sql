CREATE TEMP TABLE feeder_expired AS
SELECT c.StaffID, c.TeamID
FROM main.Staff_Contracts c
JOIN main.Staff_DriverData d ON d.StaffID = c.StaffID
WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31
  AND NOT EXISTS (
    SELECT 1 FROM main.Races r WHERE r.State = 1 AND r.SeasonID = (SELECT CurrentSeason FROM main.Player_State))
  AND c.EndSeason < (SELECT CurrentSeason FROM main.Player_State)
  AND EXISTS (
    SELECT 1 FROM main.Staff_Contracts k
    JOIN main.Staff_DriverData o ON o.StaffID = k.StaffID
    WHERE k.StaffID <> c.StaffID AND k.ContractType = 0 AND k.TeamID = c.TeamID AND k.PosInTeam = c.PosInTeam
      AND k.EndSeason >= (SELECT CurrentSeason FROM main.Player_State));
DELETE FROM main.Staff_Contracts
WHERE ContractType = 0
  AND EXISTS (SELECT 1 FROM feeder_expired e WHERE e.StaffID = Staff_Contracts.StaffID AND e.TeamID = Staff_Contracts.TeamID);
UPDATE main.Staff_DriverData
SET FeederSeriesAssignedCarNumber = (
  SELECT c.PosInTeam FROM main.Staff_Contracts c
  WHERE c.StaffID = Staff_DriverData.StaffID AND c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31
  ORDER BY c.EndSeason DESC, c.StartDay, c.TeamID LIMIT 1)
WHERE StaffID IN (SELECT StaffID FROM feeder_expired);
