CREATE TRIGGER IF NOT EXISTS SW_FeederSeasonStandings2_OnDay
AFTER UPDATE OF Day ON Player_State
WHEN NEW.Day > OLD.Day AND EXISTS(SELECT 1 FROM Races_FeatureRaceResults r
            WHERE r.SeasonID=NEW.CurrentSeason AND r.RaceFormula IN (2,3)
              AND NOT EXISTS(SELECT 1 FROM Races_DriverStandings d WHERE d.SeasonID=NEW.CurrentSeason AND d.DriverID=r.DriverID AND d.RaceFormula=r.RaceFormula)
              AND EXISTS(SELECT 1 FROM Races_DriverStandings b WHERE b.SeasonID=NEW.CurrentSeason-1 AND b.RaceFormula=r.RaceFormula))
BEGIN
 INSERT OR IGNORE INTO Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
 SELECT NEW.CurrentSeason, x.DriverID, CAST(ROUND(SUM(x.Pts)) AS INTEGER), 0, 0, 0, x.F
 FROM (
   SELECT DriverID, RaceFormula AS F, IFNULL(ChampionshipPoints,0) AS Pts FROM Races_FeatureRaceResults WHERE SeasonID=NEW.CurrentSeason AND RaceFormula IN (2,3)
   UNION ALL
   SELECT DriverID, RaceFormula, IFNULL(ChampionshipPoints,0) FROM Races_SprintResults WHERE SeasonID=NEW.CurrentSeason AND RaceFormula IN (2,3)
   UNION ALL
   SELECT DriverID, RaceFormula, IFNULL(ChampionshipPoints,0) FROM Races_QualifyingResults WHERE SeasonID=NEW.CurrentSeason AND RaceFormula IN (2,3)
   UNION ALL
   SELECT c.StaffID, t.Formula, 0 FROM Staff_Contracts c JOIN Teams t ON t.TeamID=c.TeamID
   WHERE c.ContractType=0 AND t.Formula IN (2,3) AND c.StaffID IN (SELECT StaffID FROM Staff_DriverData)
 ) x
 WHERE EXISTS(SELECT 1 FROM Races_FeatureRaceResults r WHERE r.SeasonID=NEW.CurrentSeason AND r.RaceFormula=x.F
     AND NOT EXISTS(SELECT 1 FROM Races_DriverStandings d WHERE d.SeasonID=r.SeasonID AND d.DriverID=r.DriverID AND d.RaceFormula=r.RaceFormula))
   AND EXISTS(SELECT 1 FROM Races_DriverStandings b WHERE b.SeasonID=NEW.CurrentSeason-1 AND b.RaceFormula=x.F)
 GROUP BY x.DriverID, x.F;
 UPDATE Races_DriverStandings
 SET Position=(SELECT COUNT(*)+1 FROM Races_DriverStandings b
               WHERE b.SeasonID=Races_DriverStandings.SeasonID AND b.RaceFormula=Races_DriverStandings.RaceFormula
                 AND (b.Points > Races_DriverStandings.Points OR (b.Points = Races_DriverStandings.Points AND b.DriverID <> Races_DriverStandings.DriverID AND COALESCE(
                   (SELECT SUM(CASE WHEN r.DriverID = b.DriverID THEN 1 ELSE -1 END) FROM Races_FeatureRaceResults r
                    WHERE r.SeasonID = b.SeasonID AND r.RaceFormula = b.RaceFormula AND r.DriverID IN (b.DriverID, Races_DriverStandings.DriverID)
                    GROUP BY r.FinishingPos HAVING SUM(CASE WHEN r.DriverID = b.DriverID THEN 1 ELSE -1 END) <> 0
                    ORDER BY r.FinishingPos LIMIT 1),
                   CASE WHEN b.DriverID < Races_DriverStandings.DriverID THEN 1 ELSE -1 END) > 0)))
 WHERE SeasonID=NEW.CurrentSeason
   AND RaceFormula IN (SELECT n.RaceFormula FROM Races_DriverStandings n
                       WHERE n.RaceFormula IN (2,3) AND n.Position=0 AND n.SeasonID=NEW.CurrentSeason);
END;
