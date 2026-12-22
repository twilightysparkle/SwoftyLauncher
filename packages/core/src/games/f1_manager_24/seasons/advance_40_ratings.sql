-- ratings=real: every staff member the kept team does not employ takes the season's ratings.
UPDATE main.Staff_PerformanceStats AS m SET Val = ss.Val, Max = ss.Max FROM s.Staff_PerformanceStats AS ss
  WHERE m.StaffID = ss.StaffID AND m.StatID = ss.StatID AND m.StaffID NOT IN (SELECT StaffID FROM temp._mine) AND (m.Val IS NOT ss.Val OR m.Max IS NOT ss.Max);
INSERT OR IGNORE INTO main.Staff_PerformanceStats (StaffID, StatID, Val, Max) SELECT StaffID, StatID, Val, Max FROM s.Staff_PerformanceStats
  WHERE StaffID IN (SELECT StaffID FROM main.Staff_GameData) AND StaffID NOT IN (SELECT StaffID FROM temp._mine);
UPDATE main.Staff_DriverData AS m SET Improvability = ss.Improvability, Aggression = ss.Aggression, Marketability = ss.Marketability, TargetMarketability = ss.TargetMarketability
  FROM s.Staff_DriverData AS ss WHERE m.StaffID = ss.StaffID AND m.StaffID NOT IN (SELECT StaffID FROM temp._mine);
DELETE FROM main.Staff_PerformanceStats_StartOfMonth;
INSERT INTO main.Staff_PerformanceStats_StartOfMonth (StaffID, StatID, Val) SELECT StaffID, StatID, Val FROM main.Staff_PerformanceStats;
