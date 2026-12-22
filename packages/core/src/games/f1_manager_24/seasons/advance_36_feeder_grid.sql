-- The F2 and F3 seats (teams 11-31) take the season's drivers. Whoever the player signed (and, with market=game, an
-- AI team signed) keeps what they have, and their seat in the season goes to a free driver.
DROP TABLE IF EXISTS temp._signer;
DROP TABLE IF EXISTS temp._signed;
DROP TABLE IF EXISTS temp._racing;
DROP TABLE IF EXISTS temp._held;
DROP TABLE IF EXISTS temp._seat;
DROP TABLE IF EXISTS temp._put;
DROP TABLE IF EXISTS temp._left;
DROP TABLE IF EXISTS temp._gone;
DELETE FROM main.Swofty_Career WHERE Key = 'feeder_stale';
-- the teams themselves go with their line-ups: the season's values outright, and its colour rows
UPDATE main.Teams AS m SET TeamName = ss.TeamName, TeamNameLocKey = ss.TeamNameLocKey, Location = ss.Location,
    CountryID = ss.CountryID, PredictedRanking = ss.PredictedRanking, FirstYearWithCurrentBranding = ss.FirstYearWithCurrentBranding
  FROM s.Teams AS ss WHERE m.TeamID = ss.TeamID AND m.TeamID BETWEEN 11 AND 31;
DELETE FROM main.Teams_Colours WHERE TeamID BETWEEN 11 AND 31 AND ColourID IN (
  SELECT ColourID FROM v.Teams_Colours UNION SELECT ColourID FROM s.Teams_Colours);
INSERT OR REPLACE INTO main.Teams_Colours (ColourID, TeamID, Colour)
  SELECT ColourID, TeamID, Colour FROM s.Teams_Colours WHERE TeamID BETWEEN 11 AND 31;
CREATE TEMP TABLE _signer AS SELECT TeamID FROM temp._keep;
INSERT INTO _signer SELECT TeamID FROM main.Teams WHERE (TeamID BETWEEN 1 AND 10 OR TeamID = 32) AND (SELECT v FROM temp._p WHERE k = 'market') = 'game';
CREATE TEMP TABLE _signed AS SELECT DISTINCT c.StaffID FROM main.Staff_Contracts c JOIN main.Staff_GameData g ON g.StaffID = c.StaffID
  WHERE c.ContractType IN (0, 3) AND g.StaffType = 0 AND c.TeamID IN (SELECT TeamID FROM temp._signer);
CREATE TEMP TABLE _racing AS SELECT DISTINCT StaffID FROM main.Staff_Contracts
  WHERE ContractType = 0 AND PosInTeam IN (1, 2) AND (TeamID BETWEEN 1 AND 10 OR TeamID = 32);
-- really retired in the save, as opposed to kept back for being too young: they stay retired
-- (old enough for it, or raced since the career began)
CREATE TEMP TABLE _gone AS SELECT g.StaffID FROM main.Staff_GameData g JOIN main.Staff_BasicData b ON b.StaffID = g.StaffID
  WHERE g.Retired <> 0 AND g.StaffType = 0 AND (
    ((SELECT Day FROM main.Player_State) - b.DOB) / 365.25 >= 30
    OR g.StaffID IN (SELECT DriverID FROM main.Races_DriverStandings WHERE SeasonID >= COALESCE(
      (SELECT json_extract(Value, '$.start') FROM main.Swofty_Career WHERE Key = 'progressive'), (SELECT v FROM temp._p WHERE k = 'from'))));
CREATE TEMP TABLE _held AS SELECT StaffID, TeamID, PosInTeam FROM
  (SELECT StaffID, TeamID, PosInTeam, row_number() OVER (PARTITION BY StaffID ORDER BY TeamID, PosInTeam) AS r
   FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31
   AND StaffID IN (SELECT StaffID FROM temp._signed) AND StaffID NOT IN (SELECT StaffID FROM temp._racing))
  WHERE r = 1;
-- the seats to fill: every driver seat the season or the save has, less the ones still held
CREATE TEMP TABLE _seat AS
  SELECT x.TeamID, x.pos,
    (SELECT min(k.StaffID) FROM s.Staff_Contracts k JOIN s.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0
      WHERE k.ContractType = 0 AND k.TeamID = x.TeamID AND k.PosInTeam = x.pos) AS listed
  FROM (
    SELECT k.TeamID, k.PosInTeam AS pos FROM s.Staff_Contracts k JOIN s.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0
      WHERE k.ContractType = 0 AND k.TeamID BETWEEN 11 AND 31
    UNION
    SELECT k.TeamID, k.PosInTeam FROM main.Staff_Contracts k JOIN main.Staff_GameData g ON g.StaffID = k.StaffID AND g.StaffType = 0
      WHERE k.ContractType = 0 AND k.TeamID BETWEEN 11 AND 31) x
  JOIN main.Teams t ON t.TeamID = x.TeamID AND x.pos BETWEEN 1 AND CASE t.Formula WHEN 2 THEN 2 ELSE 3 END
  WHERE NOT EXISTS (SELECT 1 FROM temp._held h WHERE h.TeamID = x.TeamID AND h.PosInTeam = x.pos);
CREATE TEMP TABLE _left AS SELECT DISTINCT c.StaffID FROM main.Staff_Contracts c JOIN main.Staff_GameData g ON g.StaffID = c.StaffID
  WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31 AND g.StaffType = 0 AND c.StaffID NOT IN (SELECT StaffID FROM temp._held);
DELETE FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31
  AND StaffID IN (SELECT StaffID FROM main.Staff_GameData WHERE StaffType = 0)
  AND NOT EXISTS (SELECT 1 FROM temp._held h WHERE h.StaffID = Staff_Contracts.StaffID AND h.TeamID = Staff_Contracts.TeamID);
-- the season's own driver where nobody else has a claim on them
CREATE TEMP TABLE _put (TeamID INTEGER, pos INTEGER, StaffID INTEGER UNIQUE, PRIMARY KEY (TeamID, pos));
INSERT OR IGNORE INTO _put SELECT TeamID, pos, listed FROM temp._seat
  WHERE listed IN (SELECT StaffID FROM main.Staff_DriverData)
  AND listed NOT IN (SELECT StaffID FROM temp._signed) AND listed NOT IN (SELECT StaffID FROM temp._racing)
  AND listed NOT IN (SELECT StaffID FROM temp._gone)
  ORDER BY TeamID, pos;
-- the other seats: first the season's feeder drivers left without theirs, then the best free driver
WITH gap AS (
  SELECT TeamID, pos, row_number() OVER (ORDER BY TeamID, pos) AS n FROM temp._seat s
  WHERE NOT EXISTS (SELECT 1 FROM temp._put p WHERE p.TeamID = s.TeamID AND p.pos = s.pos)),
free AS (
  SELECT g.StaffID, g.StaffID IN (SELECT StaffID FROM temp._junior) AS listed,
    ((SELECT Day FROM main.Player_State) - b.DOB) / 365.25 AS age, b.IsGeneratedStaff = 1 AND b.DOB_ISO = '1970-01-01' AS made,
    (SELECT min(k.TeamID) FROM s.Staff_Contracts k WHERE k.StaffID = g.StaffID AND k.ContractType = 0 AND k.TeamID BETWEEN 11 AND 31) AS team,
    (SELECT avg(x.Val) FROM main.Staff_PerformanceStats x WHERE x.StaffID = g.StaffID) AS rating
  FROM main.Staff_GameData g
  JOIN main.Staff_BasicData b ON b.StaffID = g.StaffID
  JOIN main.Staff_DriverData d ON d.StaffID = g.StaffID
  WHERE g.StaffType = 0 AND g.StaffID NOT IN (SELECT StaffID FROM temp._signed) AND g.StaffID NOT IN (SELECT StaffID FROM temp._racing)
  AND g.StaffID NOT IN (SELECT StaffID FROM temp._put) AND g.StaffID NOT IN (SELECT StaffID FROM temp._held)
  AND g.StaffID NOT IN (SELECT StaffID FROM temp._gone) AND g.StaffID NOT IN (SELECT StaffID FROM temp._hidden)
  AND (g.StaffID IN (SELECT StaffID FROM temp._junior)
    OR (g.Retired = 0 AND g.StaffID NOT IN (SELECT StaffID FROM main.Staff_Contracts WHERE ContractType IN (0, 3))))),
pool AS (
  SELECT StaffID, row_number() OVER (ORDER BY listed DESC, CASE WHEN listed THEN team END, age < 16, age >= 25, made, rating DESC, StaffID) AS n FROM free)
INSERT INTO _put SELECT g.TeamID, g.pos, p.StaffID FROM gap g JOIN pool p ON p.n = g.n;
INSERT INTO main.Staff_Contracts (StaffID, ContractType, TeamID, PosInTeam, StartDay, EndSeason, Salary, StartingBonus, RaceBonus, RaceBonusTargetPos, BreakoutClause, AffiliateDualRoleClause)
  SELECT p.StaffID, 0, p.TeamID, p.pos,
    COALESCE(k.StartDay, (SELECT Day FROM main.Player_State)), COALESCE(k.EndSeason, (SELECT v FROM temp._p WHERE k = 'to')), COALESCE(k.Salary, 100000),
    COALESCE(k.StartingBonus, 0), COALESCE(k.RaceBonus, 0), COALESCE(k.RaceBonusTargetPos, 1), COALESCE(k.BreakoutClause, 0.5), COALESCE(k.AffiliateDualRoleClause, 0)
  FROM temp._put p JOIN temp._seat s ON s.TeamID = p.TeamID AND s.pos = p.pos
  LEFT JOIN s.Staff_Contracts k ON k.StaffID = s.listed AND k.ContractType = 0 AND k.TeamID = p.TeamID AND k.PosInTeam = p.pos;
UPDATE main.Staff_GameData SET Retired = 0 WHERE Retired <> 0 AND StaffID IN (SELECT StaffID FROM temp._put);
-- licences and titles the season gives its own drivers, never taking one away
UPDATE main.Staff_DriverData AS m SET HasSuperLicense = max(m.HasSuperLicense, ss.HasSuperLicense),
    HasRacedEnoughToJoinF1 = max(m.HasRacedEnoughToJoinF1, ss.HasRacedEnoughToJoinF1),
    HasWonF2 = COALESCE(m.HasWonF2, ss.HasWonF2), HasWonF3 = COALESCE(m.HasWonF3, ss.HasWonF3)
  FROM s.Staff_DriverData AS ss WHERE m.StaffID = ss.StaffID AND m.StaffID IN (SELECT StaffID FROM temp._put)
  AND m.StaffID IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31);
-- and their real birth date, which a career started on a season without line-ups does not hold
UPDATE main.Staff_BasicData AS m SET DOB = ss.DOB, DOB_ISO = ss.DOB_ISO
  FROM s.Staff_BasicData AS ss WHERE m.StaffID = ss.StaffID AND m.StaffID IN (SELECT StaffID FROM temp._put)
  AND m.StaffID IN (SELECT StaffID FROM s.Staff_Contracts WHERE ContractType = 0 AND TeamID BETWEEN 11 AND 31);
UPDATE main.Staff_DriverData SET FeederSeriesAssignedCarNumber = NULL
  WHERE StaffID IN (SELECT StaffID FROM temp._left) AND StaffID NOT IN (SELECT StaffID FROM temp._put);
-- car numbers are the car slots of a team: a held driver keeps theirs, and the seat at that slot takes the holder's
UPDATE main.Staff_DriverData SET FeederSeriesAssignedCarNumber = (
    SELECT COALESCE(
      (SELECT h.PosInTeam FROM temp._held h JOIN main.Staff_DriverData d ON d.StaffID = h.StaffID
        WHERE h.TeamID = p.TeamID AND d.FeederSeriesAssignedCarNumber = p.pos), p.pos)
    FROM temp._put p WHERE p.StaffID = Staff_DriverData.StaffID)
  WHERE StaffID IN (SELECT StaffID FROM temp._put);
-- race engineers of the teams
DROP TABLE IF EXISTS temp._pairs;
CREATE TEMP TABLE _pairs AS
  SELECT p.StaffID AS driver, min(c.StaffID) AS engineer
  FROM temp._put p
  JOIN main.Staff_Contracts c ON c.TeamID = p.TeamID AND c.PosInTeam = p.pos AND c.ContractType = 0
  JOIN main.Staff_GameData g ON g.StaffID = c.StaffID AND g.StaffType = 2
  GROUP BY p.StaffID;
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0 WHERE IsCurrentAssignment = 1 AND RaceEngineerID IN (
    SELECT c.StaffID FROM main.Staff_Contracts c JOIN main.Staff_GameData g ON g.StaffID = c.StaffID AND g.StaffType = 2
    WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31)
  AND DriverID NOT IN (SELECT StaffID FROM temp._signed) AND DriverID NOT IN (SELECT StaffID FROM temp._held)
  AND DriverID NOT IN (SELECT StaffID FROM temp._racing);
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 0
  WHERE IsCurrentAssignment = 1 AND DriverID IN (SELECT StaffID FROM temp._put);
UPDATE main.Staff_RaceEngineerDriverAssignments SET IsCurrentAssignment = 1
  WHERE (DriverID, RaceEngineerID) IN (SELECT driver, engineer FROM temp._pairs);
INSERT INTO main.Staff_RaceEngineerDriverAssignments (DriverID, RaceEngineerID, DaysTogether, RelationshipLevel, IsCurrentAssignment)
  SELECT driver, engineer, 0, 0, 1 FROM temp._pairs p WHERE NOT EXISTS
  (SELECT 1 FROM main.Staff_RaceEngineerDriverAssignments a WHERE a.DriverID = p.driver AND a.RaceEngineerID = p.engineer);
DROP TABLE temp._pairs; DROP TABLE temp._signer; DROP TABLE temp._signed; DROP TABLE temp._racing; DROP TABLE temp._held;
DROP TABLE temp._seat; DROP TABLE temp._put; DROP TABLE temp._left; DROP TABLE temp._gone;
