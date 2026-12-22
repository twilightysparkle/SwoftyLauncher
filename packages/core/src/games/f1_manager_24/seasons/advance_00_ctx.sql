-- Needs ATTACHed s (season M) and v (season N), and temp._p(k, v) with:
--   from, to          the marker year N and the year M being applied (to = Player_State.CurrentSeason)
--   w1                week_1_monday(to) as a day serial
--   market, ratings, pace, regs, calendar    real | game
--   my_drivers        keep | real
--   your_car          carry | follow
DROP TABLE IF EXISTS temp._ctx;
DROP TABLE IF EXISTS temp._cat;
DROP TABLE IF EXISTS temp._keep;
DROP TABLE IF EXISTS temp._ai;
DROP TABLE IF EXISTS temp._grid;
DROP TABLE IF EXISTS temp._mine;
DROP TABLE IF EXISTS temp._pace_reset;
DROP TABLE IF EXISTS temp._pace_follow;
CREATE TEMP TABLE _ctx AS SELECT
  (SELECT TeamID FROM main.Player LIMIT 1) AS team,
  (SELECT count(*) FROM main.Player WHERE IFNULL(CustomTeamEnabled, 0) = 1 AND TeamID = 32) AS custom;
CREATE TEMP TABLE _cat (TeamID INTEGER PRIMARY KEY);
INSERT INTO _cat SELECT 32 FROM _ctx WHERE custom = 1;
CREATE TEMP TABLE _keep (TeamID INTEGER PRIMARY KEY);
INSERT OR IGNORE INTO _keep SELECT TeamID FROM _cat;
INSERT OR IGNORE INTO _keep SELECT team FROM _ctx WHERE custom = 0 AND team BETWEEN 1 AND 10 AND (SELECT v FROM temp._p WHERE k = 'my_drivers') = 'keep';
CREATE TEMP TABLE _ai AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10 AND TeamID NOT IN (SELECT TeamID FROM _keep);
CREATE TEMP TABLE _grid AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10 OR TeamID IN (SELECT TeamID FROM _cat);
CREATE TEMP TABLE _mine AS SELECT DISTINCT StaffID FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID IN (SELECT TeamID FROM _keep);
CREATE TEMP TABLE _pace_reset AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10
  AND NOT (TeamID = (SELECT team FROM _ctx) AND (SELECT custom FROM _ctx) = 0);
CREATE TEMP TABLE _pace_follow AS SELECT team AS TeamID FROM _ctx WHERE custom = 0 AND team BETWEEN 1 AND 10 AND (SELECT v FROM temp._p WHERE k = 'your_car') = 'follow';
