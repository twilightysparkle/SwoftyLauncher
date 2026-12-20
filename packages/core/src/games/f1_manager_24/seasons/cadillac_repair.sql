 DELETE FROM Races_DriverStandings WHERE RaceFormula=1 AND SeasonID=(SELECT CurrentSeason FROM Player_State) AND Points=0 AND (DriverID IN(8,17) OR DriverID IN(SELECT StaffID FROM Staff_Contracts WHERE TeamID=32 AND ContractType=0 AND PosInTeam IN(1,2) AND StaffID IN(SELECT StaffID FROM Staff_DriverData)));
 DELETE FROM Staff_Contracts WHERE TeamID=32 AND ContractType=0 AND PosInTeam IN(1,2) AND StaffID NOT IN(8,17) AND StaffID IN(SELECT StaffID FROM Staff_DriverData);
 DELETE FROM Staff_Contracts WHERE StaffID IN(8,17) AND ContractType=0 AND TeamID<>32;
 INSERT OR REPLACE INTO Staff_Contracts (StaffID,ContractType,TeamID,PosInTeam,StartDay,EndSeason,Salary,StartingBonus,RaceBonus,RaceBonusTargetPos,BreakoutClause,AffiliateDualRoleClause) VALUES (8,0,32,1,45658,2027,7000000,0,0,1,0.5,0);
 INSERT OR REPLACE INTO Staff_Contracts (StaffID,ContractType,TeamID,PosInTeam,StartDay,EndSeason,Salary,StartingBonus,RaceBonus,RaceBonusTargetPos,BreakoutClause,AffiliateDualRoleClause) VALUES (17,0,32,2,45340,2027,1000000,0,0,1,0.5,0);
 DELETE FROM Staff_ContractOffers WHERE TeamID=32 AND StaffID IN(8,17);
 INSERT INTO "Board_Objectives" ("TeamID","Type","StartYear","TargetEndYear","State","EndYear") SELECT 32,1,2026,2030,0,NULL WHERE NOT EXISTS(SELECT 1 FROM "Board_Objectives" WHERE "TeamID"=32);
 INSERT INTO "Parts_TeamHistory" ("SeasonID","TeamID","EngineManufacturer") SELECT 2025,32,1 WHERE NOT EXISTS(SELECT 1 FROM "Parts_TeamHistory" WHERE "SeasonID"=2025 AND "TeamID"=32);
 INSERT INTO "Parts_TeamHistory" ("SeasonID","TeamID","EngineManufacturer") SELECT 2026,32,1 WHERE NOT EXISTS(SELECT 1 FROM "Parts_TeamHistory" WHERE "SeasonID"=2026 AND "TeamID"=32);
 INSERT INTO "Buildings_HQ" ("BuildingID","BuildingType","TeamID","DegradationValue","BuildingState","WorkDone") SELECT 161,16,32,1,2,NULL WHERE NOT EXISTS(SELECT 1 FROM "Buildings_HQ" WHERE "BuildingType"=16 AND "TeamID"=32);
 INSERT INTO "Custom_Engine_Allocations" ("teamId","engineId") SELECT 32,1 WHERE NOT EXISTS(SELECT 1 FROM "Custom_Engine_Allocations" WHERE "teamId"=32);
 INSERT OR IGNORE INTO Races_TeamStandings (SeasonID,TeamID,Points,Position,LastPointsChange,LastPositionChange,RaceFormula)
  SELECT s.SeasonID,32,0,(SELECT COUNT(*) FROM Races_TeamStandings x WHERE x.SeasonID=s.SeasonID AND x.RaceFormula=1 AND x.TeamID<>32)+1,0,0,1
  FROM (SELECT DISTINCT SeasonID FROM Races_TeamStandings WHERE RaceFormula=1) s;
 INSERT OR IGNORE INTO Races_DriverStandings (SeasonID,DriverID,Points,Position,LastPointsChange,LastPositionChange,RaceFormula)
  SELECT CurrentSeason,8,0,(SELECT COALESCE(MAX(x.Position),0) FROM Races_DriverStandings x WHERE x.SeasonID=p.CurrentSeason AND x.RaceFormula=1)+1,0,0,1 FROM Player_State p;
 INSERT OR IGNORE INTO Races_DriverStandings (SeasonID,DriverID,Points,Position,LastPointsChange,LastPositionChange,RaceFormula)
  SELECT CurrentSeason,17,0,(SELECT COALESCE(MAX(x.Position),0) FROM Races_DriverStandings x WHERE x.SeasonID=p.CurrentSeason AND x.RaceFormula=1)+1,0,0,1 FROM Player_State p;
 INSERT OR IGNORE INTO Races_TeamPerformance (SeasonID,TeamID,TrackID,Straights,SlowCorners,MediumCorners,FastCorners)
  SELECT SeasonID,32,TrackID,Straights,SlowCorners,MediumCorners,FastCorners FROM Races_TeamPerformance WHERE TeamID=7;
 CREATE TABLE IF NOT EXISTS Custom_S33_TriggerState(TriggerName TEXT PRIMARY KEY,Fired INTEGER NOT NULL DEFAULT 0);
 INSERT OR REPLACE INTO Custom_S33_TriggerState (TriggerName,Fired) VALUES ('SW_CADILLAC_GRID2',1);
 INSERT OR REPLACE INTO Custom_S33_TriggerState (TriggerName,Fired) VALUES ('SW_CADILLAC_GRID',1);
