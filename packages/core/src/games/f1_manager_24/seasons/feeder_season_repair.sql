INSERT OR IGNORE INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
SELECT s.CurrentSeason, x.DriverID, CAST(ROUND(SUM(x.Pts)) AS INTEGER), 0, 0, 0, x.F
FROM main.Player_State s
JOIN (
  SELECT SeasonID, DriverID, RaceFormula AS F, IFNULL(ChampionshipPoints, 0) AS Pts
  FROM main.Races_FeatureRaceResults WHERE RaceFormula IN (2, 3)
  UNION ALL
  SELECT SeasonID, DriverID, RaceFormula, IFNULL(ChampionshipPoints, 0)
  FROM main.Races_SprintResults WHERE RaceFormula IN (2, 3)
  UNION ALL
  SELECT SeasonID, DriverID, RaceFormula, IFNULL(ChampionshipPoints, 0)
  FROM main.Races_QualifyingResults WHERE RaceFormula IN (2, 3)
  UNION ALL
  SELECT p.CurrentSeason, c.StaffID, t.Formula, 0
  FROM main.Staff_Contracts c
  JOIN main.Teams t ON t.TeamID = c.TeamID
  JOIN main.Player_State p
  WHERE c.ContractType = 0 AND t.Formula IN (2, 3) AND c.StaffID IN (SELECT StaffID FROM main.Staff_DriverData)
) x ON x.SeasonID = s.CurrentSeason
WHERE (NOT EXISTS (SELECT 1 FROM main.Races_DriverStandings d WHERE d.SeasonID = s.CurrentSeason AND d.RaceFormula = x.F)
    OR EXISTS (SELECT 1 FROM main.Races_FeatureRaceResults r WHERE r.SeasonID = s.CurrentSeason AND r.RaceFormula = x.F
      AND NOT EXISTS (SELECT 1 FROM main.Races_DriverStandings d WHERE d.SeasonID = r.SeasonID AND d.DriverID = r.DriverID AND d.RaceFormula = r.RaceFormula)))
  AND EXISTS (SELECT 1 FROM main.Races_DriverStandings b WHERE b.SeasonID = s.CurrentSeason - 1 AND b.RaceFormula = x.F)
GROUP BY x.DriverID, x.F;
