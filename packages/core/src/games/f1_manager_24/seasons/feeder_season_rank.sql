UPDATE main.Races_DriverStandings
SET Position = (SELECT COUNT(*) + 1 FROM main.Races_DriverStandings b
  WHERE b.SeasonID = Races_DriverStandings.SeasonID AND b.RaceFormula = Races_DriverStandings.RaceFormula
    AND (b.Points > Races_DriverStandings.Points OR (b.Points = Races_DriverStandings.Points AND b.DriverID <> Races_DriverStandings.DriverID AND COALESCE(
      (SELECT SUM(CASE WHEN r.DriverID = b.DriverID THEN 1 ELSE -1 END) FROM main.Races_FeatureRaceResults r
       WHERE r.SeasonID = b.SeasonID AND r.RaceFormula = b.RaceFormula AND r.DriverID IN (b.DriverID, Races_DriverStandings.DriverID)
       GROUP BY r.FinishingPos HAVING SUM(CASE WHEN r.DriverID = b.DriverID THEN 1 ELSE -1 END) <> 0
       ORDER BY r.FinishingPos LIMIT 1),
      CASE WHEN b.DriverID < Races_DriverStandings.DriverID THEN 1 ELSE -1 END) > 0)))
WHERE SeasonID = (SELECT CurrentSeason FROM main.Player_State)
  AND RaceFormula IN (SELECT n.RaceFormula FROM main.Races_DriverStandings n
    WHERE n.RaceFormula IN (2, 3) AND n.Position = 0 AND n.SeasonID = (SELECT CurrentSeason FROM main.Player_State));
