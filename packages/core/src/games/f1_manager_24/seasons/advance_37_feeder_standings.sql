-- One standings row for every F2 and F3 driver and team of the season, drivers in id order as the season packs start them.
DELETE FROM main.Races_DriverStandings WHERE SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND RaceFormula IN (2, 3);
INSERT INTO main.Races_DriverStandings (SeasonID, DriverID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
  SELECT (SELECT v FROM temp._p WHERE k = 'to'), StaffID, 0, row_number() OVER (PARTITION BY Formula ORDER BY StaffID), 0, 0, Formula
  FROM (SELECT DISTINCT c.StaffID, t.Formula
    FROM main.Staff_Contracts c
    JOIN main.Teams t ON t.TeamID = c.TeamID AND t.Formula IN (2, 3)
    JOIN main.Staff_GameData g ON g.StaffID = c.StaffID AND g.StaffType = 0
    WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31);
DELETE FROM main.Races_TeamStandings WHERE SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND TeamID BETWEEN 11 AND 31;
INSERT INTO main.Races_TeamStandings (SeasonID, TeamID, Points, Position, LastPointsChange, LastPositionChange, RaceFormula)
  SELECT (SELECT v FROM temp._p WHERE k = 'to'), TeamID, 0, 0, 0, 0, Formula FROM main.Teams
  WHERE TeamID BETWEEN 11 AND 31 AND Formula IN (2, 3);
