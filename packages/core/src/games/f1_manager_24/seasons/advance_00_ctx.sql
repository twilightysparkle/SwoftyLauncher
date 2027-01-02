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
  (SELECT count(*) FROM main.Player WHERE IFNULL(CustomTeamEnabled, 0) = 1) AS custom;
CREATE TEMP TABLE _cat (TeamID INTEGER PRIMARY KEY);
INSERT INTO _cat SELECT 32 FROM _ctx WHERE custom = 1;
CREATE TEMP TABLE _keep (TeamID INTEGER PRIMARY KEY);
INSERT OR IGNORE INTO _keep SELECT TeamID FROM _cat;
INSERT OR IGNORE INTO _keep SELECT team FROM _ctx WHERE team BETWEEN 1 AND 10 AND (SELECT v FROM temp._p WHERE k = 'my_drivers') = 'keep';
CREATE TEMP TABLE _ai AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10 AND TeamID NOT IN (SELECT TeamID FROM _keep);
CREATE TEMP TABLE _grid AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10 OR TeamID IN (SELECT TeamID FROM _cat);
CREATE TEMP TABLE _mine AS SELECT DISTINCT StaffID FROM main.Staff_Contracts WHERE ContractType = 0 AND TeamID IN (SELECT TeamID FROM _keep);
CREATE TEMP TABLE _pace_reset AS SELECT TeamID FROM main.Teams WHERE TeamID BETWEEN 1 AND 10
  AND TeamID IS NOT (SELECT team FROM _ctx);
CREATE TEMP TABLE _pace_follow AS SELECT team AS TeamID FROM _ctx WHERE team BETWEEN 1 AND 10 AND (SELECT v FROM temp._p WHERE k = 'your_car') = 'follow';
-- the feeder drivers of a season that ships its own F2 and F3 line-ups (empty for one that keeps the stock juniors).
-- 2024 is the game's own database, whose line-ups are the season's own.
DROP TABLE IF EXISTS temp._junior;
CREATE TEMP TABLE _junior AS SELECT c.StaffID FROM s.Staff_Contracts c JOIN s.Staff_GameData g ON g.StaffID = c.StaffID
  WHERE c.ContractType = 0 AND c.TeamID BETWEEN 11 AND 31 AND g.StaffType = 0
  AND (EXISTS (SELECT 1 FROM s.sqlite_master WHERE type = 'table' AND name = 'Custom_SW_Juniors')
    OR EXISTS (SELECT 1 FROM s.Swofty_Career WHERE Key = 'year' AND (CAST(Value AS INTEGER) = 2024 OR CAST(Value AS INTEGER) >= 2026)));
DROP TABLE IF EXISTS temp._hidden;
CREATE TEMP TABLE _hidden (StaffID INTEGER PRIMARY KEY);
