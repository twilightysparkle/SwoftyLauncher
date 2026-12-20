CREATE TEMP TABLE feeder_seat AS
SELECT row_number() OVER (ORDER BY c.TeamID, c.PosInTeam) AS n, c.TeamID, c.PosInTeam, c.StaffID AS Dup
FROM main.Staff_Contracts c
WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31
  AND EXISTS (
    SELECT 1 FROM main.Staff_Contracts k
    WHERE k.StaffID = c.StaffID AND k.ContractType = 0 AND k.TeamID BETWEEN 11 AND 31
      AND (k.StartDay, k.TeamID, k.PosInTeam) < (c.StartDay, c.TeamID, c.PosInTeam));
CREATE TEMP TABLE feeder_pool AS
SELECT row_number() OVER (
         ORDER BY CASE WHEN ((SELECT Day FROM main.Player_State) - b.DOB) / 365.25 < 25 THEN 0 ELSE 1 END, b.DOB DESC, d.StaffID
       ) AS n,
       d.StaffID AS Free
FROM main.Staff_DriverData d
JOIN main.Staff_GameData g ON g.StaffID = d.StaffID
JOIN main.Staff_BasicData b ON b.StaffID = d.StaffID
WHERE g.Retired = 0
  AND d.StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts)
  AND ((SELECT Day FROM main.Player_State) - b.DOB) / 365.25 >= 18;
