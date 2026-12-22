-- After market and calendar (run when either is real): the F1 standings rows of the season follow the line-up and the last season's final order. Needs no played round of the season.
DELETE FROM main.Races_DriverStandings WHERE SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND RaceFormula = 1;
INSERT INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
  SELECT (SELECT v FROM temp._p WHERE k = 'to'), c.StaffID, 0, ROW_NUMBER() OVER (ORDER BY p.Position IS NULL, p.Position, c.TeamID, c.PosInTeam), 0, 0, 1
  FROM (SELECT k.StaffID, MIN(k.TeamID) AS TeamID, MIN(k.PosInTeam) AS PosInTeam FROM main.Staff_Contracts k
        JOIN main.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0
        WHERE k.ContractType = 0 AND k.TeamID IN (SELECT TeamID FROM temp._grid) AND k.PosInTeam IN (1, 2) GROUP BY k.StaffID) c
  LEFT JOIN main.Races_DriverStandings p ON p.SeasonID = (SELECT v FROM temp._p WHERE k = 'from') AND p.RaceFormula = 1 AND p.DriverID = c.StaffID AND p.Position > 0;
DELETE FROM main.Races_TeamStandings WHERE SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND RaceFormula = 1;
INSERT INTO main.Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
  SELECT (SELECT v FROM temp._p WHERE k = 'to'), t.TeamID, 0, ROW_NUMBER() OVER (ORDER BY p.Position IS NULL, p.Position, t.TeamID), 0, 0, 1
  FROM main.Teams t LEFT JOIN main.Races_TeamStandings p ON p.SeasonID = (SELECT v FROM temp._p WHERE k = 'from') AND p.RaceFormula = 1 AND p.TeamID = t.TeamID AND p.Position > 0
  WHERE t.TeamID IN (SELECT TeamID FROM temp._grid);
