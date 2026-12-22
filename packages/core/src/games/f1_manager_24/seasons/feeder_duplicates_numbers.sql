UPDATE main.Staff_DriverData
SET FeederSeriesAssignedCarNumber = (
  SELECT s.PosInTeam FROM feeder_seat s JOIN feeder_pool p ON p.n = s.n WHERE p.Free = Staff_DriverData.StaffID)
WHERE StaffID IN (SELECT p.Free FROM feeder_seat s JOIN feeder_pool p ON p.n = s.n);
