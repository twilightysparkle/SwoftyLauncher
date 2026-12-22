-- market=real: AI teams (1-10 minus the kept ones) take the season's contracts.
-- flags an earlier advance added up (the game itself writes 2 to HasRacedEnoughToJoinF1)
UPDATE main.Staff_DriverData SET HasSuperLicense = min(max(HasSuperLicense, 0), 1) WHERE HasSuperLicense NOT IN (0, 1);
UPDATE main.Staff_DriverData SET HasRacedEnoughToJoinF1 = 0 WHERE HasRacedEnoughToJoinF1 < 0;
UPDATE main.Staff_GameData SET Retired = min(max(Retired, 0), 1) WHERE Retired NOT IN (0, 1);
DROP TABLE IF EXISTS temp._seat_gone;
CREATE TEMP TABLE _seat_gone AS SELECT o.* FROM main.Staff_Contracts o WHERE o.ContractType = 0 AND o.TeamID IN (SELECT TeamID FROM temp._ai)
  AND o.StaffID IN (SELECT k.StaffID FROM main.Staff_Contracts k WHERE k.ContractType = 0 AND k.TeamID IN (SELECT TeamID FROM temp._keep));
-- someone released from the player's team goes into the career history, as a stint that has ended
INSERT OR IGNORE INTO main.Staff_CareerHistory (StaffID, TeamID, StartDay, EndDay, PosInTeam)
  SELECT StaffID, TeamID, StartDay, (SELECT Day FROM main.Player_State), PosInTeam FROM main.Staff_Contracts
  WHERE ContractType = 0 AND TeamID = (SELECT team FROM temp._ctx) AND TeamID IN (SELECT TeamID FROM temp._ai)
  AND StaffID NOT IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0 AND TeamID = (SELECT team FROM temp._ctx));
DELETE FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID IN (SELECT TeamID FROM temp._ai);
INSERT OR REPLACE INTO main.Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause)
  SELECT StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause
  FROM s.Staff_Contracts k WHERE k.ContractType = 0 AND k.TeamID IN (SELECT TeamID FROM temp._ai)
  AND k.StaffID IN (SELECT StaffID FROM main.Staff_GameData)
  AND k.StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID IN (SELECT TeamID FROM temp._keep));
-- a seat the season gives to a driver the kept team holds is filled by the best free super-licence driver (the Create a Team rule)
DROP TABLE IF EXISTS temp._gap;
DROP TABLE IF EXISTS temp._pool;
CREATE TEMP TABLE _gap AS SELECT TeamID, pos, row_number() OVER (ORDER BY TeamID, pos) AS n FROM
  (SELECT t.TeamID, p.pos FROM temp._ai t CROSS JOIN (SELECT 1 AS pos UNION SELECT 2) p
   WHERE NOT EXISTS (SELECT 1 FROM main.Staff_Contracts k JOIN main.Staff_GameData g ON g.StaffID = k.StaffID
                     WHERE k.TeamID = t.TeamID AND k.PosInTeam = p.pos AND k.ContractType = 0 AND g.StaffType = 0));
CREATE TEMP TABLE _pool AS SELECT StaffID, row_number() OVER (ORDER BY pos IS NULL, pos, StaffID) AS n FROM
  (SELECT g.StaffID, p.Position AS pos FROM main.Staff_GameData g
   LEFT JOIN main.Races_DriverStandings p ON p.DriverID = g.StaffID AND p.SeasonID = (SELECT v FROM temp._p WHERE k = 'from') AND p.RaceFormula = 1
   WHERE g.StaffType = 0 AND g.Retired = 0
   AND NOT EXISTS (SELECT 1 FROM main.Staff_Contracts c WHERE c.StaffID = g.StaffID AND c.ContractType = 0)
   AND g.StaffID NOT IN (SELECT StaffID FROM temp._junior) AND g.StaffID NOT IN (SELECT StaffID FROM temp._hidden)
   AND g.StaffID NOT IN (SELECT StaffID FROM s.Staff_GameData WHERE Retired = 1)
   AND g.StaffID IN (SELECT StaffID FROM main.Staff_DriverData WHERE HasSuperLicense = 1));
INSERT INTO main.Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause)
  SELECT p.StaffID, 0, g.TeamID, g.pos,
    COALESCE(x.StartDay, (SELECT Day FROM main.Player_State)), COALESCE(x.EndSeason, (SELECT v FROM temp._p WHERE k = 'to') + 1), COALESCE(x.Salary, 1000000),
    COALESCE(x.StartingBonus, 0), COALESCE(x.RaceBonus, 0), COALESCE(x.RaceBonusTargetPos, 1), COALESCE(x.BreakoutClause, 0.5), COALESCE(x.AffiliateDualRoleClause, 0)
  FROM temp._gap g JOIN temp._pool p ON p.n = g.n
  LEFT JOIN temp._seat_gone x ON x.TeamID = g.TeamID AND x.PosInTeam = g.pos AND x.ContractType = 0;
UPDATE main.Staff_DriverData SET AssignedCarNumber = (
    SELECT c.PosInTeam FROM main.Staff_Contracts c WHERE c.StaffID = Staff_DriverData.StaffID AND c.ContractType = 0
    AND c.PosInTeam IN (1, 2) AND c.TeamID IN (SELECT TeamID FROM temp._grid))
  WHERE StaffID IN (SELECT c.StaffID FROM main.Staff_Contracts c WHERE c.ContractType = 0 AND c.PosInTeam IN (1, 2) AND c.TeamID IN (SELECT TeamID FROM temp._grid));
-- racing numbers
DELETE FROM main."Staff_DriverNumbers" WHERE ("Number") IN (SELECT "Number" FROM v."Staff_DriverNumbers" AS x WHERE 1 EXCEPT SELECT "Number" FROM s."Staff_DriverNumbers");
INSERT OR REPLACE INTO main."Staff_DriverNumbers" ("Number", "CurrentHolder") SELECT "Number", "CurrentHolder" FROM s."Staff_DriverNumbers" AS x WHERE 1 AND ("Number") NOT IN (SELECT "Number" FROM v."Staff_DriverNumbers");
UPDATE main."Staff_DriverNumbers" AS m SET "CurrentHolder" = CASE WHEN m."CurrentHolder" IS vv."CurrentHolder" AND (ss."CurrentHolder" IS NULL OR ss."CurrentHolder" IN (SELECT "StaffID" FROM main."Staff_DriverData")) THEN ss."CurrentHolder" ELSE m."CurrentHolder" END FROM v."Staff_DriverNumbers" AS vv, s."Staff_DriverNumbers" AS ss WHERE m."Number" = ss."Number" AND vv."Number" = ss."Number" AND ss."CurrentHolder" IS NOT vv."CurrentHolder" AND 1;
-- retirements and licence flags: the season's value unless the game has changed it (flags are never added up)
UPDATE main."Staff_GameData" AS m SET "Retired" = CASE WHEN m."Retired" IS vv."Retired" THEN ss."Retired" ELSE m."Retired" END FROM v."Staff_GameData" AS vv, s."Staff_GameData" AS ss WHERE m."StaffID" = ss."StaffID" AND vv."StaffID" = ss."StaffID" AND ss."Retired" IS NOT vv."Retired" AND ss.StaffID NOT IN (SELECT StaffID FROM temp._mine);
UPDATE main."Staff_DriverData" AS m SET "HasSuperLicense" = CASE WHEN m."HasSuperLicense" IS vv."HasSuperLicense" THEN ss."HasSuperLicense" ELSE m."HasSuperLicense" END FROM v."Staff_DriverData" AS vv, s."Staff_DriverData" AS ss WHERE m."StaffID" = ss."StaffID" AND vv."StaffID" = ss."StaffID" AND ss."HasSuperLicense" IS NOT vv."HasSuperLicense" AND ss.StaffID NOT IN (SELECT StaffID FROM temp._mine);
UPDATE main."Staff_DriverData" AS m SET "HasRacedEnoughToJoinF1" = CASE WHEN m."HasRacedEnoughToJoinF1" IS vv."HasRacedEnoughToJoinF1" THEN ss."HasRacedEnoughToJoinF1" ELSE m."HasRacedEnoughToJoinF1" END FROM v."Staff_DriverData" AS vv, s."Staff_DriverData" AS ss WHERE m."StaffID" = ss."StaffID" AND vv."StaffID" = ss."StaffID" AND ss."HasRacedEnoughToJoinF1" IS NOT vv."HasRacedEnoughToJoinF1" AND ss.StaffID NOT IN (SELECT StaffID FROM temp._mine);
-- whoever the season signs and lists as active is not retired, even if the save had retired them
UPDATE main.Staff_GameData SET Retired = 0 WHERE Retired = 1
  AND StaffID IN (SELECT StaffID FROM s.Staff_GameData WHERE Retired = 0)
  AND EXISTS (SELECT 1 FROM main.Staff_Contracts k JOIN s.Staff_Contracts n
    ON n.StaffID = k.StaffID AND n.TeamID = k.TeamID AND n.ContractType = k.ContractType
    WHERE k.StaffID = Staff_GameData.StaffID AND k.ContractType = 0 AND k.TeamID IN (SELECT TeamID FROM temp._ai));
DROP TABLE IF EXISTS temp._pairs;
CREATE TEMP TABLE _pairs AS
  WITH seats AS (
    SELECT c.TeamID, c.PosInTeam,
           min(CASE WHEN g.StaffType = 0 THEN c.StaffID END) AS driver,
           min(CASE WHEN g.StaffType = 2 THEN c.StaffID END) AS engineer
    FROM main.Staff_Contracts c JOIN main.Staff_GameData g USING (StaffID)
    WHERE c.ContractType = 0 AND c.TeamID IN (SELECT TeamID FROM temp._grid) AND c.PosInTeam IN (1, 2)
    GROUP BY c.TeamID, c.PosInTeam
    HAVING sum(g.StaffType = 0) = 1 AND sum(g.StaffType = 2) = 1)
  SELECT driver, engineer FROM seats
  WHERE driver IN (SELECT driver FROM seats GROUP BY driver HAVING count(*) = 1)
    AND engineer IN (SELECT engineer FROM seats GROUP BY engineer HAVING count(*) = 1);
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0
  WHERE IsCurrentAssignment = 1 AND (DriverID IN (SELECT driver FROM temp._pairs) OR RaceEngineerID IN (SELECT engineer FROM temp._pairs))
  AND (DriverID, RaceEngineerID) NOT IN (SELECT driver, engineer FROM temp._pairs);
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 1
  WHERE IsCurrentAssignment IS NOT 1 AND (DriverID, RaceEngineerID) IN (SELECT driver, engineer FROM temp._pairs);
INSERT INTO main.Staff_RaceEngineerDriverAssignments (DriverID, RaceEngineerID, DaysTogether, RelationshipLevel, IsCurrentAssignment)
  SELECT driver, engineer, 0, 0, 1 FROM temp._pairs p WHERE NOT EXISTS
  (SELECT 1 FROM main.Staff_RaceEngineerDriverAssignments a WHERE a.DriverID = p.driver AND a.RaceEngineerID = p.engineer);
DROP TABLE temp._pairs; DROP TABLE temp._gap; DROP TABLE temp._pool; DROP TABLE temp._seat_gone;
