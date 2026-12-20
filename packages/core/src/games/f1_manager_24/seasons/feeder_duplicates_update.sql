UPDATE main.Staff_Contracts
SET StaffID = (
  SELECT p.Free FROM feeder_seat s JOIN feeder_pool p ON p.n = s.n
  WHERE s.TeamID = Staff_Contracts.TeamID AND s.PosInTeam = Staff_Contracts.PosInTeam AND s.Dup = Staff_Contracts.StaffID)
WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31
  AND EXISTS (
    SELECT 1 FROM feeder_seat s JOIN feeder_pool p ON p.n = s.n
    WHERE s.TeamID = Staff_Contracts.TeamID AND s.PosInTeam = Staff_Contracts.PosInTeam AND s.Dup = Staff_Contracts.StaffID);
