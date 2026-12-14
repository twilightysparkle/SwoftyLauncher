use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::history::{Finish, Session};
use super::weather::{self, Preset, Slot};
use super::*;
use crate::games::f1_manager_24::saves::{
    self,
    tests::{career_file, temp},
};

const DRIVER_RECORD: &str = "FirstWin INTEGER, FirstWinTrackID INTEGER, LastWin INTEGER, LastWinTrackID INTEGER, \
  FirstPodium INTEGER, FirstPodiumTrackID INTEGER, FirstPoints INTEGER, FirstPointsTrackID INTEGER, \
  TotalStarts INTEGER NOT NULL DEFAULT 0, TotalFinishes INTEGER NOT NULL DEFAULT 0, BestFinish INTEGER, \
  BestFinishYear INTEGER, BestFinishTrackID INTEGER, TotalSprintWins INTEGER NOT NULL DEFAULT 0, \
  TotalPoles INTEGER NOT NULL DEFAULT 0, TotalWins INTEGER NOT NULL DEFAULT 0, TotalPodiums INTEGER NOT NULL DEFAULT 0, \
  TotalPointsScoringFinishes INTEGER NOT NULL DEFAULT 0, TotalPointsScored INTEGER NOT NULL DEFAULT 0, \
  TotalFastestLaps INTEGER NOT NULL DEFAULT 0, BestChampionPlace INTEGER, BestChampionshipYear INTEGER, \
  TotalChampionshipWins INTEGER NOT NULL DEFAULT 0, TotalChampionshipPodiums INTEGER NOT NULL DEFAULT 0, \
  BestSprintFinish INTEGER, BestSprintFinishYear INTEGER, BestSprintFinishTrackID INTEGER";

const TEAM_RECORD: &str = "FirstWin INTEGER, FirstWinTrackID INTEGER, LastWin INTEGER, LastWinTrackID INTEGER, \
  FirstPodium INTEGER, FirstPodiumTrackID INTEGER, FirstPoints INTEGER, FirstPointsTrackID INTEGER, \
  TotalDriverStarts INTEGER NOT NULL DEFAULT 0, TotalDriverFinishes INTEGER NOT NULL DEFAULT 0, BestFinish INTEGER, \
  BestFinishYear INTEGER, BestFinishTrackID INTEGER, TotalDriverSprintWins INTEGER NOT NULL DEFAULT 0, \
  TotalDriverPoles INTEGER NOT NULL DEFAULT 0, TotalDriverWins INTEGER NOT NULL DEFAULT 0, \
  TotalDriverPodiums INTEGER NOT NULL DEFAULT 0, TotalDriverPointsScoringFinishes INTEGER NOT NULL DEFAULT 0, \
  TotalDriverPoints INTEGER NOT NULL DEFAULT 0, TotalDriverFastestLaps INTEGER NOT NULL DEFAULT 0, \
  BestConstructorChampionshipPlace INTEGER, BestConstructorChampionshipYear INTEGER, \
  TotalConstructorChampionshipWins INTEGER NOT NULL DEFAULT 0, TotalConstructorChampionshipPodiums INTEGER NOT NULL DEFAULT 0, \
  TotalUniqueStarts INTEGER NOT NULL DEFAULT 0, TotalUniqueFinishes INTEGER NOT NULL DEFAULT 0, \
  TotalUniquePodiums INTEGER NOT NULL DEFAULT 0, BestSprintFinish INTEGER, BestSprintFinishYear INTEGER, \
  BestSprintFinishTrackID INTEGER";

/// Three seasons of two F1 teams and two F2 teams, four drivers each: 2023 from before the career, 2024 its first
/// season (over), and 2025 with Bahrain run (a sprint weekend) and two races to come.
const SCHEMA: &str = "
CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY NOT NULL);
CREATE TABLE Teams (Formula INTEGER NOT NULL DEFAULT 1, TeamID INTEGER PRIMARY KEY NOT NULL, TeamName TEXT NOT NULL);
CREATE TABLE Player (FirstName TEXT, LastName TEXT, TeamID INTEGER);
CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
CREATE TABLE Player_Record (StartSeason INTEGER NOT NULL PRIMARY KEY, TotalDriverStarts INTEGER NOT NULL DEFAULT 0,
  TotalDriverWins INTEGER NOT NULL DEFAULT 0, TotalDriverPodiums INTEGER NOT NULL DEFAULT 0,
  TotalDriverPoints INTEGER NOT NULL DEFAULT 0, TotalUniquePodiums INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY NOT NULL, FirstName TEXT NOT NULL, LastName TEXT NOT NULL,
  CountryID INTEGER NOT NULL);
CREATE TABLE Countries_RaceRecord (CountryID INTEGER NOT NULL, Formula INTEGER NOT NULL DEFAULT 1,
  TotalStarts INTEGER NOT NULL DEFAULT 0, TotalPodiums INTEGER NOT NULL DEFAULT 0, TotalWins INTEGER NOT NULL DEFAULT 0,
  TotalChampionships INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (CountryID, Formula));
CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY NOT NULL, RainMin decimal (4, 3) NOT NULL,
  RainMax decimal (4, 3) NOT NULL, TemperatureMin decimal (3, 1) NOT NULL, TemperatureMax decimal (3, 1) NOT NULL);
CREATE TABLE Races_Enum_WeekendType (Type INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, SeasonID INTEGER NOT NULL, Day INTEGER NOT NULL,
  TrackID INTEGER NOT NULL, State INTEGER NOT NULL, RainPractice decimal (4, 3) NOT NULL,
  TemperaturePractice decimal (3, 1) NOT NULL, WeatherStatePractice INTEGER NOT NULL,
  RainQualifying decimal (4, 3) NOT NULL, TemperatureQualifying decimal (3, 1) NOT NULL,
  WeatherStateQualifying INTEGER NOT NULL, RainRace decimal (4, 3) NOT NULL, TemperatureRace decimal (3, 1) NOT NULL,
  WeatherStateRace INTEGER NOT NULL, WeekendType INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Regulations_Enum_Changes (ChangeID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL,
  CurrentValue bigint (20) NOT NULL, MinValue bigint (20) NOT NULL, MaxValue bigint (20) NOT NULL);
CREATE TABLE Regulations_NonTechnical_PointSchemes (PointScheme INTEGER NOT NULL, RacePos INTEGER NOT NULL,
  Points INTEGER NOT NULL, PRIMARY KEY (PointScheme, RacePos));
CREATE TABLE Races_Results (Season INTEGER NOT NULL, RaceID INTEGER NOT NULL, FinishingPos INTEGER NOT NULL,
  DriverID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Laps INTEGER NOT NULL, Time decimal (8, 3) NOT NULL,
  FastestLap decimal (8, 3) NOT NULL, Points INTEGER NOT NULL, DNF INTEGER NOT NULL, SuccessfulOvertakes INTEGER NOT NULL,
  StartingPos INTEGER NOT NULL, FuelUsed decimal (10, 4) NOT NULL DEFAULT 0.0, PRIMARY KEY (Season, RaceID, FinishingPos));
CREATE TABLE Races_SprintResults (SeasonID INTEGER NOT NULL, RaceID INTEGER NOT NULL, FinishingPos INTEGER NOT NULL,
  DriverID INTEGER NOT NULL, TeamID INTEGER NOT NULL, FastestLap DECIMAL (5, 2) NOT NULL, DNF INTEGER NOT NULL,
  LapCount INTEGER NOT NULL, TimeDeltaFromLead DECIMAL (5, 2) NOT NULL, GridPenalty INTEGER NOT NULL,
  AverageLap INTEGER, RaceScore INTEGER, RaceTime DECIMAL (5, 2) NOT NULL, RaceFormula INTEGER DEFAULT (1),
  ChampionshipPoints INTEGER DEFAULT (0), PRIMARY KEY (SeasonID, RaceID, FinishingPos, RaceFormula));
CREATE TABLE Races_FeatureRaceResults (SeasonID INT, RaceID INT, FinishingPos INT, DriverID INT, TeamID INT,
  FastestLap NUM, LapCount INT, TimeDeltaFromLead NUM, RaceTime NUM, RaceFormula INT,
  ChampionshipPoints INTEGER DEFAULT (0), PRIMARY KEY (SeasonID, RaceID, FinishingPos, RaceFormula));
CREATE TABLE Races_QualifyingResults (SeasonID INTEGER NOT NULL, RaceID INTEGER NOT NULL,
  QualifyingStage INTEGER NOT NULL, SprintShootout INTEGER NOT NULL, FinishingPos INTEGER NOT NULL,
  DriverID INTEGER NOT NULL, TeamID INTEGER NOT NULL, FastestLap decimal (5, 2) NOT NULL, DNF INTEGER NOT NULL,
  LapCount INTEGER DEFAULT 0, GridPenalty INTEGER NOT NULL, RaceFormula INTEGER DEFAULT (1),
  ChampionshipPoints INTEGER DEFAULT (0),
  PRIMARY KEY (SeasonID, RaceID, QualifyingStage, SprintShootout, FinishingPos, RaceFormula));
CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL,
  Position INTEGER NOT NULL, LastPointsChange INTEGER DEFAULT 0, LastPositionChange INTEGER DEFAULT 0,
  RaceFormula INTEGER DEFAULT (1) NOT NULL, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
CREATE TABLE Races_TeamStandings (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Points INTEGER NOT NULL,
  Position INTEGER NOT NULL, LastPointsChange INTEGER DEFAULT 0, LastPositionChange INTEGER DEFAULT 0,
  RaceFormula INTEGER DEFAULT (1), PRIMARY KEY (TeamID, SeasonID));

INSERT INTO Seasons VALUES (2023), (2024), (2025);
INSERT INTO Teams VALUES (1, 1, 'Ferrari'), (1, 2, 'McLaren'), (2, 11, 'Prema'), (2, 12, 'ART');
INSERT INTO Player VALUES ('Jo', 'Manager', 2);
INSERT INTO Player_State VALUES (45730, 2025);
INSERT INTO Player_Record VALUES (2024, 4, 1, 2, 53, 2);
INSERT INTO Staff_BasicData VALUES (1, 'Lewis', 'Hamilton', 1), (2, 'Charles', 'Leclerc', 2), (3, 'Lando', 'Norris', 1),
  (4, 'Oscar', 'Piastri', 3), (21, 'Ollie', 'Bearman', 1), (22, 'Victor', 'Martins', 4), (23, 'Paul', 'Aron', 5),
  (24, 'Zane', 'Maloney', 6);
INSERT INTO Countries_RaceRecord VALUES (1, 1, 1000, 300, 100, 10), (2, 1, 400, 50, 10, 0), (3, 1, 300, 20, 5, 1);
INSERT INTO Races_Tracks VALUES (1, 'AlbertPark'), (2, 'Bahrain'), (3, 'Jeddah');
INSERT INTO Races_Templates VALUES (1, 0.2, 0.2, 10, 31), (2, 0, 0, 20, 30), (3, 0.05, 0.05, 25, 32);
INSERT INTO Races_Enum_WeekendType VALUES (0, 'Normal'), (1, 'Sprint'), (2, 'RQF');
INSERT INTO Races VALUES (1, 2023, 44995, 2, 2, 0, 25, 1, 0, 25, 1, 0, 25, 1, 0),
  (5, 2024, 45360, 2, 2, 0, 25, 1, 0, 25, 1, 0, 25, 1, 0),
  (10, 2025, 45725, 2, 2, 0, 25, 1, 0, 25, 1, 0, 25, 1, 1),
  (11, 2025, 45739, 3, 0, 0, 28, 1, 1, 27, 8, 0, 29, 2, 0),
  (12, 2025, 45753, 1, 0, 0, 22, 4, 0, 21, 4, 0, 23, 4, 0);
INSERT INTO Regulations_Enum_Changes VALUES (7, 'PointScheme', 1, 1, 3), (9, 'FastestLapBonusPoint', 1, 0, 1);
INSERT INTO Regulations_NonTechnical_PointSchemes VALUES (1, 1, 25), (1, 2, 18), (1, 3, 15), (1, 4, 12), (1, 5, 10),
  (1, 6, 8), (1, 7, 6), (1, 8, 4), (1, 9, 2), (1, 10, 1), (1, 11, 0), (2, 1, 10), (2, 2, 8), (2, 3, 6), (2, 4, 5),
  (2, 5, 4), (2, 6, 3), (2, 7, 2), (2, 8, 1), (2, 9, 0), (2, 10, 0), (2, 11, 0);

INSERT INTO Races_Results VALUES (2023, 1, 1, 2, 1, 57, 5500.0, 90.5, 26, 0, 2, 1, 100),
  (2023, 1, 2, 1, 1, 57, 5503.0, 91.0, 18, 0, 2, 2, 100), (2023, 1, 3, 4, 2, 57, 5510.0, 91.2, 15, 0, 2, 3, 100),
  (2023, 1, 4, 3, 2, 57, 5520.0, 91.4, 12, 0, 2, 4, 100),
  (2024, 5, 1, 1, 1, 57, 5450.0, 91.0, 25, 0, 2, 1, 100), (2024, 5, 2, 2, 1, 57, 5452.0, 91.1, 18, 0, 2, 2, 100),
  (2024, 5, 3, 3, 2, 57, 5460.0, 91.3, 15, 0, 2, 3, 100), (2024, 5, 4, 4, 2, 57, 5470.0, 90.0, 13, 0, 2, 4, 100),
  (2025, 10, 1, 3, 2, 57, 5400.5, 92.0, 25, 0, 5, 2, 100), (2025, 10, 2, 1, 1, 57, 5405.25, 91.5, 19, 0, 3, 1, 101),
  (2025, 10, 3, 2, 1, 57, 5410.0, 92.5, 15, 0, 1, 3, 99), (2025, 10, 4, 4, 2, 30, 2800.0, 93.0, 0, 1, 0, 4, 50);
INSERT INTO Races_SprintResults VALUES (2025, 10, 1, 1, 1, 93.1, 0, 19, 0, 0, 95.5, 7.5, 1800.2, 1, 8),
  (2025, 10, 2, 3, 2, 93.0, 0, 19, 1.5, 0, 95.7, 7.2, 1801.7, 1, 7),
  (2025, 10, 3, 2, 1, 93.4, 0, 19, 3.0, 0, 95.9, 6.9, 1803.2, 1, 6),
  (2025, 10, 4, 4, 2, 93.6, 0, 19, 4.5, 0, 96.1, 6.0, 1804.7, 1, 5),
  (2025, 10, 1, 21, 11, 100.0, 0, 23, 0, 0, 101.1, 7.0, 2300.0, 2, 11),
  (2025, 10, 2, 22, 12, 100.4, 0, 23, 2.0, 0, 101.3, 6.0, 2302.0, 2, 8),
  (2025, 10, 3, 23, 11, 100.6, 0, 23, 4.0, 0, 101.5, 5.0, 2304.0, 2, 6),
  (2025, 10, 4, 24, 12, 100.8, 0, 23, 6.0, 0, 101.7, 4.0, 2306.0, 2, 5);
INSERT INTO Races_FeatureRaceResults VALUES (2025, 10, 1, 22, 12, 99.5, 32, 0, 3300.0, 2, 25),
  (2025, 10, 2, 21, 11, 99.0, 32, 1.2, 3301.2, 2, 19), (2025, 10, 3, 24, 12, 99.8, 32, 3.4, 3303.4, 2, 15),
  (2025, 10, 4, 23, 11, 100.1, 32, 5.6, 3305.6, 2, 12);
INSERT INTO Races_QualifyingResults VALUES (2025, 10, 3, 0, 1, 1, 1, 89.1, 0, 3, 0, 1, 0),
  (2025, 10, 3, 0, 2, 3, 2, 89.2, 0, 3, 0, 1, 0), (2025, 10, 3, 0, 3, 2, 1, 89.3, 0, 3, 0, 1, 0),
  (2025, 10, 3, 0, 4, 4, 2, 89.4, 0, 3, 0, 1, 0), (2025, 10, 1, 0, 1, 21, 11, 98.1, 0, 8, 0, 2, 2),
  (2025, 10, 1, 0, 2, 22, 12, 98.2, 0, 8, 0, 2, 0), (2025, 10, 1, 0, 3, 23, 11, 98.3, 0, 8, 0, 2, 0),
  (2025, 10, 1, 0, 4, 24, 12, 98.4, 0, 8, 0, 2, 0);
INSERT INTO Races_DriverStandings VALUES (2023, 2, 26, 1, 26, 0, 1), (2023, 1, 18, 2, 18, 0, 1),
  (2023, 4, 15, 3, 15, 0, 1), (2023, 3, 12, 4, 12, 0, 1),
  (2024, 1, 25, 1, 25, 0, 1), (2024, 2, 18, 2, 18, 0, 1), (2024, 3, 15, 3, 15, 0, 1), (2024, 4, 13, 4, 13, 0, 1),
  (2025, 3, 32, 1, 32, 0, 1), (2025, 1, 27, 2, 27, 0, 1), (2025, 2, 21, 3, 21, 0, 1), (2025, 4, 5, 4, 5, 0, 1),
  (2025, 22, 33, 1, 33, 0, 2), (2025, 21, 32, 2, 32, 0, 2), (2025, 24, 20, 3, 20, 0, 2), (2025, 23, 18, 4, 18, 0, 2);
INSERT INTO Races_TeamStandings VALUES (2023, 1, 44, 1, 44, 0, 1), (2023, 2, 27, 2, 27, 0, 1),
  (2024, 1, 43, 1, 43, 0, 1), (2024, 2, 28, 2, 28, 0, 1), (2025, 1, 48, 1, 48, 0, 1), (2025, 2, 37, 2, 37, 0, 1),
  (2025, 12, 53, 1, 53, 0, 2), (2025, 11, 50, 2, 50, 0, 2);
";

const RECORDS: &str = "
INSERT INTO Staff_Driver_RaceRecordPerSeason (StaffID, SeasonID, TeamID, TotalStarts, TotalFinishes, TotalWins,
  TotalPodiums, TotalPoles, TotalFastestLaps, TotalPointsScoringFinishes, TotalPointsScored, TotalSprintWins,
  FirstWin, FirstWinTrackID, LastWin, LastWinTrackID, FirstPodium, FirstPodiumTrackID, FirstPoints, FirstPointsTrackID,
  BestFinish, BestFinishYear, BestFinishTrackID, BestSprintFinish, BestSprintFinishYear, BestSprintFinishTrackID,
  BestChampionPlace) VALUES
  (1, 2025, 1, 1, 1, 0, 1, 1, 1, 1, 19, 1, NULL, NULL, NULL, NULL, 2025, 2, 2025, 2, 2, 2025, 2, 1, 2025, 2, NULL),
  (3, 2025, 2, 1, 1, 1, 1, 0, 0, 1, 25, 0, 2025, 2, 2025, 2, 2025, 2, 2025, 2, 1, 2025, 2, 2, 2025, 2, NULL),
  (2, 2025, 1, 1, 1, 0, 1, 0, 0, 1, 15, 0, NULL, NULL, NULL, NULL, 2025, 2, 2025, 2, 3, 2025, 2, 3, 2025, 2, NULL),
  (4, 2025, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 4, 2025, 2, 4, 2025, 2, NULL),
  (1, 2024, 1, 1, 1, 1, 1, 0, 0, 1, 25, 0, 2024, 2, 2024, 2, 2024, 2, 2024, 2, 1, 2024, 2, NULL, NULL, NULL, 1),
  (2, 2024, 1, 1, 1, 0, 1, 0, 0, 1, 18, 0, NULL, NULL, NULL, NULL, 2024, 2, 2024, 2, 2, 2024, 2, NULL, NULL, NULL, 2),
  (21, 2025, 11, 1, 1, 0, 1, 0, 0, 1, 19, 1, NULL, NULL, NULL, NULL, 2025, 2, 2025, 2, 2, 2025, 2, 1, 2025, 2, NULL),
  (22, 2025, 12, 1, 1, 1, 1, 0, 0, 1, 25, 0, 2025, 2, 2025, 2, 2025, 2, 2025, 2, 1, 2025, 2, 2, 2025, 2, NULL);
INSERT INTO Staff_Driver_RaceRecordSinceGameStart (StaffID, Formula, TotalStarts, TotalFinishes, TotalWins,
  TotalPodiums, TotalPoles, TotalFastestLaps, TotalPointsScoringFinishes, TotalPointsScored, TotalSprintWins,
  FirstWin, FirstWinTrackID, LastWin, LastWinTrackID, FirstPodium, FirstPodiumTrackID, FirstPoints, FirstPointsTrackID,
  BestFinish, BestFinishYear, BestFinishTrackID, BestChampionPlace, BestChampionshipYear, TotalChampionshipWins,
  TotalChampionshipPodiums) VALUES
  (1, 1, 2, 2, 1, 2, 1, 1, 2, 44, 1, 2024, 2, 2024, 2, 2024, 2, 2024, 2, 1, 2024, 2, 1, 2024, 1, 1),
  (3, 1, 2, 2, 1, 2, 0, 0, 2, 40, 0, 2025, 2, 2025, 2, 2024, 2, 2024, 2, 1, 2025, 2, 3, 2024, 0, 1),
  (2, 1, 2, 2, 0, 2, 0, 0, 2, 33, 0, NULL, NULL, NULL, NULL, 2024, 2, 2024, 2, 2, 2024, 2, 2, 2024, 0, 1),
  (4, 1, 2, 1, 0, 0, 0, 1, 1, 13, 0, NULL, NULL, NULL, NULL, NULL, NULL, 2024, 2, 4, 2024, 2, 4, 2024, 0, 0),
  (21, 2, 1, 1, 0, 1, 0, 0, 1, 19, 1, NULL, NULL, NULL, NULL, 2025, 2, 2025, 2, 2, 2025, 2, NULL, NULL, 0, 0),
  (22, 2, 1, 1, 1, 1, 0, 0, 1, 25, 0, 2025, 2, 2025, 2, 2025, 2, 2025, 2, 1, 2025, 2, NULL, NULL, 0, 0);
INSERT INTO Staff_Driver_RaceRecordBeforeGameStart (StaffID, Formula, TotalStarts, TotalWins, TotalPodiums,
  TotalPointsScored, FirstWin, FirstWinTrackID, LastWin, LastWinTrackID, BestFinish, BestFinishYear, BestFinishTrackID,
  BestChampionPlace, BestChampionshipYear, TotalChampionshipWins, TotalChampionshipPodiums) VALUES
  (1, 1, 311, 103, 197, 4405, 2007, 1, 2021, 3, 1, 2007, 1, 1, 2008, 7, 14),
  (2, 1, 120, 5, 30, 1074, 2019, 2, 2023, 2, 1, 2019, 2, 1, 2023, 1, 2),
  (3, 1, 100, 0, 13, 633, NULL, NULL, NULL, NULL, 2, 2021, 1, 6, 2021, 0, 0),
  (4, 1, 22, 0, 2, 97, NULL, NULL, NULL, NULL, 2, 2023, 1, 8, 2023, 0, 0);
INSERT INTO Teams_RaceRecordPerSeason (TeamID, SeasonID, TotalDriverStarts, TotalDriverFinishes, TotalDriverWins,
  TotalDriverPodiums, TotalDriverPoles, TotalDriverFastestLaps, TotalDriverPointsScoringFinishes, TotalDriverPoints,
  TotalDriverSprintWins, TotalUniqueStarts, TotalUniqueFinishes, TotalUniquePodiums, FirstWin, FirstWinTrackID,
  LastWin, LastWinTrackID, BestFinish, BestFinishYear, BestFinishTrackID) VALUES
  (1, 2025, 2, 2, 0, 2, 1, 1, 2, 34, 1, 1, 1, 1, NULL, NULL, NULL, NULL, 2, 2025, 2),
  (2, 2025, 2, 1, 1, 1, 0, 0, 1, 25, 0, 1, 1, 1, 2025, 2, 2025, 2, 1, 2025, 2),
  (11, 2025, 2, 2, 0, 1, 0, 0, 2, 31, 1, 1, 1, 1, NULL, NULL, NULL, NULL, 2, 2025, 2),
  (12, 2025, 2, 2, 1, 2, 0, 0, 2, 40, 0, 1, 1, 1, 2025, 2, 2025, 2, 1, 2025, 2);
INSERT INTO Teams_RaceRecordSinceGameStart (TeamID, TotalDriverStarts, TotalDriverWins, TotalDriverPoints,
  BestConstructorChampionshipPlace, BestConstructorChampionshipYear, TotalConstructorChampionshipWins,
  TotalConstructorChampionshipPodiums) VALUES (1, 4, 1, 77, 1, 2024, 1, 1), (2, 4, 1, 53, 2, 2024, 0, 1);
INSERT INTO Teams_RaceRecordBeforeGameStart (TeamID, TotalDriverStarts, TotalDriverWins, TotalDriverPoints,
  TotalConstructorChampionshipWins) VALUES (1, 2200, 243, 9000, 16), (2, 1900, 183, 7000, 8);
";

fn fixture_db() -> Vec<u8> {
    let t = temp("race-db");
    let path = t.join("career.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE Staff_Driver_RaceRecordPerSeason (StaffID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, \
           TeamID INTEGER NOT NULL, {DRIVER_RECORD}, PRIMARY KEY (StaffID, SeasonID, TeamID));
         CREATE TABLE Staff_Driver_RaceRecordSinceGameStart (StaffID INTEGER NOT NULL, Formula INTEGER NOT NULL, \
           {DRIVER_RECORD}, PRIMARY KEY (StaffID, Formula));
         CREATE TABLE Staff_Driver_RaceRecordBeforeGameStart (StaffID INTEGER NOT NULL, Formula INTEGER NOT NULL, \
           {DRIVER_RECORD}, PRIMARY KEY (StaffID, Formula));
         CREATE TABLE Teams_RaceRecordPerSeason (TeamID INTEGER NOT NULL, SeasonID INTEGER NOT NULL, {TEAM_RECORD}, \
           PRIMARY KEY (TeamID, SeasonID));
         CREATE TABLE Teams_RaceRecordSinceGameStart (TeamID INTEGER PRIMARY KEY NOT NULL, {TEAM_RECORD});
         CREATE TABLE Teams_RaceRecordBeforeGameStart (TeamID INTEGER PRIMARY KEY NOT NULL, {TEAM_RECORD});
         {RECORDS}"
    ))
    .unwrap();
    drop(conn);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&t).ok();
    bytes
}

fn open(name: &str) -> (Career, PathBuf) {
    let t = temp(name);
    let path = t.join("save0.sav");
    let db = fixture_db();
    std::fs::write(&path, career_file([&db, b"older".as_slice(), b"oldest"])).unwrap();
    (Career::open(&path).unwrap(), t)
}

fn int(career: &Career, query: &str) -> i64 {
    career
        .db()
        .conn
        .query_row(query, [], |r| r.get::<_, Option<i64>>(0))
        .unwrap()
        .unwrap_or(-1)
}

fn real(career: &Career, query: &str) -> f64 {
    career.db().conn.query_row(query, [], |r| r.get(0)).unwrap()
}

fn finish(order: &[(i64, bool)]) -> Vec<Finish> {
    order
        .iter()
        .map(|&(driver, dnf)| Finish { driver, dnf })
        .collect()
}

fn standing(career: &Career, season: i64, driver: i64) -> (i64, i64) {
    career
        .db()
        .conn
        .query_row(
            "SELECT Points, Position FROM Races_DriverStandings WHERE SeasonID = ?1 AND DriverID = ?2",
            [season, driver],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn team_standing(career: &Career, season: i64, team: i64) -> (i64, i64) {
    career
        .db()
        .conn
        .query_row(
            "SELECT Points, Position FROM Races_TeamStandings WHERE SeasonID = ?1 AND TeamID = ?2",
            [season, team],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn record(career: &Career, table: &str, key: &str, column: &str) -> i64 {
    int(career, &format!("SELECT {column} FROM {table} WHERE {key}"))
}

#[test]
fn sessions_and_skies_parse_the_way_players_name_them() {
    assert_eq!(Session::parse("race"), Some(Session::Race));
    assert_eq!(
        Session::parse("SQ2"),
        Some(Session::Qualifying {
            stage: 2,
            shootout: true
        })
    );
    assert_eq!(
        Session::parse("quali"),
        Some(Session::Qualifying {
            stage: 3,
            shootout: false
        })
    );
    assert_eq!(Session::parse("q4"), None);
    assert_eq!(weather::parse_state("heavy rain"), Some(32));
    assert_eq!(weather::parse_state("dry"), Some(1));
    assert_eq!(weather::parse_state("3"), None);
    assert_eq!(Slot::parse("sat"), Some(Slot::Qualifying));
    assert_eq!(Preset::parse("wet-qualifying"), Some(Preset::WetQualifying));
}

#[test]
fn a_new_winner_moves_the_points_the_championships_and_the_records() {
    let (mut career, t) = open("race-winner");
    let made = career
        .rewrite(
            10,
            Session::Race,
            1,
            &finish(&[(1, false), (3, false), (2, false), (4, true)]),
            None,
        )
        .unwrap();
    assert!(!made.is_empty());
    let row = |pos: i64, column: &str| {
        real(
            &career,
            &format!("SELECT {column} FROM Races_Results WHERE RaceID = 10 AND FinishingPos = {pos}"),
        )
    };
    assert_eq!(
        (
            row(1, "DriverID"),
            row(1, "TeamID"),
            row(1, "FastestLap"),
            row(1, "Points")
        ),
        (1.0, 1.0, 91.5, 26.0),
        "the new winner keeps his fastest lap and scores 25 and the point for it"
    );
    assert_eq!(
        (row(1, "StartingPos"), row(1, "Time"), row(1, "Laps")),
        (1.0, 5400.5, 57.0)
    );
    assert_eq!(
        (row(2, "DriverID"), row(2, "Points"), row(2, "Time")),
        (3.0, 18.0, 5405.25)
    );
    assert_eq!(
        (row(4, "DriverID"), row(4, "DNF"), row(4, "Points")),
        (4.0, 1.0, 0.0)
    );

    assert_eq!(standing(&career, 2025, 1), (34, 1));
    assert_eq!(standing(&career, 2025, 3), (25, 2));
    assert_eq!(standing(&career, 2025, 2), (21, 3));
    assert_eq!(team_standing(&career, 2025, 1), (55, 1));
    assert_eq!(team_standing(&career, 2025, 2), (30, 2));
    let last = |driver: i64, column: &str| {
        int(
            &career,
            &format!(
                "SELECT {column} FROM Races_DriverStandings WHERE SeasonID = 2025 AND DriverID = {driver}"
            ),
        )
    };
    assert_eq!(
        (last(1, "LastPointsChange"), last(1, "LastPositionChange")),
        (34, 0),
        "the game gives no change of place after a season's first race"
    );
    assert_eq!(
        (last(3, "LastPointsChange"), last(3, "LastPositionChange")),
        (25, 0)
    );

    let season = "Staff_Driver_RaceRecordPerSeason";
    let lewis = "StaffID = 1 AND SeasonID = 2025";
    let lando = "StaffID = 3 AND SeasonID = 2025";
    assert_eq!(record(&career, season, lewis, "TotalWins"), 1);
    assert_eq!(record(&career, season, lewis, "TotalPointsScored"), 26);
    assert_eq!(record(&career, season, lewis, "FirstWin"), 2025);
    assert_eq!(record(&career, season, lewis, "BestFinish"), 1);
    assert_eq!(record(&career, season, lando, "TotalWins"), 0);
    assert_eq!(record(&career, season, lando, "TotalPointsScored"), 18);
    assert_eq!(
        record(&career, season, lando, "FirstWin"),
        -1,
        "no win this season"
    );
    assert_eq!(record(&career, season, lando, "BestFinish"), 2);

    let since = "Staff_Driver_RaceRecordSinceGameStart";
    assert_eq!(record(&career, since, "StaffID = 1", "TotalWins"), 2);
    assert_eq!(record(&career, since, "StaffID = 1", "FirstWin"), 2024);
    assert_eq!(record(&career, since, "StaffID = 1", "LastWin"), 2025);
    assert_eq!(record(&career, since, "StaffID = 1", "TotalPointsScored"), 51);
    assert_eq!(record(&career, since, "StaffID = 3", "TotalWins"), 0);
    assert_eq!(record(&career, since, "StaffID = 3", "LastWin"), -1);
    assert_eq!(
        record(
            &career,
            "Staff_Driver_RaceRecordBeforeGameStart",
            "StaffID = 1",
            "TotalWins"
        ),
        103,
        "a season of the career leaves the records from before it alone"
    );
    assert_eq!(
        record(&career, "Countries_RaceRecord", "CountryID = 1", "TotalWins"),
        100,
        "both drivers are British: one win moves within the nationality"
    );

    let teams = "Teams_RaceRecordPerSeason";
    assert_eq!(
        record(
            &career,
            teams,
            "TeamID = 1 AND SeasonID = 2025",
            "TotalDriverWins"
        ),
        1
    );
    assert_eq!(
        record(
            &career,
            teams,
            "TeamID = 1 AND SeasonID = 2025",
            "TotalDriverPoints"
        ),
        41
    );
    assert_eq!(
        record(&career, teams, "TeamID = 1 AND SeasonID = 2025", "FirstWin"),
        2025
    );
    assert_eq!(
        record(
            &career,
            teams,
            "TeamID = 2 AND SeasonID = 2025",
            "TotalDriverWins"
        ),
        0
    );
    assert_eq!(
        record(&career, teams, "TeamID = 2 AND SeasonID = 2025", "LastWin"),
        -1
    );
    assert_eq!(
        record(
            &career,
            "Teams_RaceRecordSinceGameStart",
            "TeamID = 1",
            "TotalDriverWins"
        ),
        2
    );
    assert_eq!(
        record(&career, "Player_Record", "StartSeason = 2024", "TotalDriverWins"),
        0,
        "the player's McLaren lost its win"
    );
    assert_eq!(
        record(
            &career,
            "Player_Record",
            "StartSeason = 2024",
            "TotalDriverPoints"
        ),
        46
    );
    assert!(
        career.changes().len() > made.iter().filter(|c| c.edit.table == "Races_Results").count(),
        "the standings and records changes are in the change list"
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_new_order_after_the_first_race_moves_the_change_of_place_the_games_way() {
    let (mut career, t) = open("race-change");
    career
        .db()
        .conn
        .execute(
            "INSERT INTO Races VALUES (9, 2025, 45711, 1, 2, 0, 25, 1, 0, 25, 1, 0, 25, 1, 0)",
            [],
        )
        .unwrap();
    career
        .rewrite(
            10,
            Session::Race,
            1,
            &finish(&[(1, false), (3, false), (2, false), (4, true)]),
            None,
        )
        .unwrap();
    let change = |driver: i64| {
        int(
            &career,
            &format!(
                "SELECT LastPositionChange FROM Races_DriverStandings WHERE SeasonID = 2025 AND DriverID = {driver}"
            ),
        )
    };
    assert_eq!(
        (change(1), change(3), change(2)),
        (-1, 1, 0),
        "the game counts a place gained as -1 and a place lost as +1"
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_retirement_goes_to_the_back_and_the_fastest_lap_moves_with_its_point() {
    let (mut career, t) = open("race-dnf");
    career
        .rewrite(
            10,
            Session::Race,
            1,
            &finish(&[(3, false), (2, false), (4, false), (1, true)]),
            Some(4),
        )
        .unwrap();
    let row = |pos: i64, column: &str| {
        real(
            &career,
            &format!("SELECT {column} FROM Races_Results WHERE RaceID = 10 AND FinishingPos = {pos}"),
        )
    };
    assert_eq!(
        (
            row(3, "DriverID"),
            row(3, "DNF"),
            row(3, "Laps"),
            row(3, "Time"),
            row(3, "FastestLap"),
            row(3, "Points")
        ),
        (4.0, 0.0, 57.0, 5410.0, 91.5, 16.0)
    );
    assert_eq!(
        (
            row(4, "DriverID"),
            row(4, "DNF"),
            row(4, "Laps"),
            row(4, "Time"),
            row(4, "FastestLap"),
            row(4, "Points")
        ),
        (1.0, 1.0, 57.0, 5405.25, 93.0, 0.0),
        "the retired driver keeps his own laps and time"
    );
    assert_eq!((row(1, "Points"), row(2, "Points")), (25.0, 18.0));
    assert_eq!(standing(&career, 2025, 3), (32, 1));
    assert_eq!(standing(&career, 2025, 2), (24, 2));
    assert_eq!(standing(&career, 2025, 4), (21, 3));
    assert_eq!(standing(&career, 2025, 1), (8, 4));
    let season = "Staff_Driver_RaceRecordPerSeason";
    let oscar = "StaffID = 4 AND SeasonID = 2025";
    let lewis = "StaffID = 1 AND SeasonID = 2025";
    assert_eq!(
        [
            "TotalFastestLaps",
            "TotalFinishes",
            "TotalPodiums",
            "TotalPointsScoringFinishes",
            "TotalPointsScored",
        ]
        .map(|c| record(&career, season, oscar, c)),
        [1, 1, 1, 1, 16]
    );
    assert_eq!(
        [
            "TotalFastestLaps",
            "TotalFinishes",
            "TotalPodiums",
            "TotalPointsScoringFinishes",
            "TotalPointsScored",
        ]
        .map(|c| record(&career, season, lewis, c)),
        [0, 0, 0, 0, 0]
    );
    assert_eq!(record(&career, season, oscar, "FirstPodium"), 2025);
    assert_eq!(record(&career, season, lewis, "FirstPodium"), -1);
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_finisher_in_a_retirements_place_gets_a_time_behind_the_car_ahead() {
    let (mut career, t) = open("race-unretire");
    career
        .rewrite(
            10,
            Session::Race,
            1,
            &finish(&[(3, false), (4, false), (1, false), (2, false)]),
            None,
        )
        .unwrap();
    let row = |column: &str| {
        real(
            &career,
            &format!("SELECT {column} FROM Races_Results WHERE RaceID = 10 AND FinishingPos = 4"),
        )
    };
    assert_eq!(
        (
            row("DriverID"),
            row("DNF"),
            row("Laps"),
            row("Time"),
            row("Points")
        ),
        (2.0, 0.0, 57.0, 5411.0, 12.0)
    );
    assert_eq!(
        record(
            &career,
            "Teams_RaceRecordPerSeason",
            "TeamID = 2 AND SeasonID = 2025",
            "TotalDriverFinishes"
        ),
        2
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn qualifying_and_the_sprint_move_poles_and_sprint_wins() {
    let (mut career, t) = open("race-quali");
    let q3 = Session::Qualifying {
        stage: 3,
        shootout: false,
    };
    career
        .rewrite(
            10,
            q3,
            1,
            &finish(&[(3, false), (1, false), (2, false), (4, false)]),
            None,
        )
        .unwrap();
    let season = "Staff_Driver_RaceRecordPerSeason";
    assert_eq!(
        record(&career, season, "StaffID = 1 AND SeasonID = 2025", "TotalPoles"),
        0
    );
    assert_eq!(
        record(&career, season, "StaffID = 3 AND SeasonID = 2025", "TotalPoles"),
        1
    );
    assert_eq!(
        record(
            &career,
            "Teams_RaceRecordPerSeason",
            "TeamID = 2 AND SeasonID = 2025",
            "TotalDriverPoles"
        ),
        1
    );
    assert_eq!(standing(&career, 2025, 3), (32, 1), "no points in Q3");

    career
        .rewrite(
            10,
            Session::Sprint,
            1,
            &finish(&[(3, false), (1, false), (2, false), (4, false)]),
            None,
        )
        .unwrap();
    let points = |driver: i64| {
        int(
            &career,
            &format!(
                "SELECT ChampionshipPoints FROM Races_SprintResults WHERE RaceID = 10 AND DriverID = {driver}"
            ),
        )
    };
    assert_eq!(
        (points(3), points(1)),
        (8, 7),
        "the sprint has no point for the fastest lap"
    );
    assert_eq!(
        real(
            &career,
            "SELECT AverageLap FROM Races_SprintResults WHERE RaceID = 10 AND FinishingPos = 1 AND RaceFormula = 1"
        ),
        95.5,
        "the sprint's decimal stats stay with the place"
    );
    assert_eq!(standing(&career, 2025, 3), (33, 1));
    assert_eq!(standing(&career, 2025, 1), (26, 2));
    assert_eq!(
        record(
            &career,
            season,
            "StaffID = 3 AND SeasonID = 2025",
            "TotalSprintWins"
        ),
        1
    );
    assert_eq!(
        record(
            &career,
            season,
            "StaffID = 3 AND SeasonID = 2025",
            "BestSprintFinish"
        ),
        1
    );
    assert_eq!(
        record(
            &career,
            season,
            "StaffID = 1 AND SeasonID = 2025",
            "TotalSprintWins"
        ),
        0
    );
    assert_eq!(
        record(
            &career,
            season,
            "StaffID = 1 AND SeasonID = 2025",
            "BestSprintFinish"
        ),
        2
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn the_feeder_series_follow_their_own_championships() {
    let (mut career, t) = open("race-feeder");
    career
        .rewrite(
            10,
            Session::Feature,
            2,
            &finish(&[(21, false), (22, false), (24, false), (23, false)]),
            None,
        )
        .unwrap();
    let points = |driver: i64| {
        int(
            &career,
            &format!(
                "SELECT ChampionshipPoints FROM Races_FeatureRaceResults WHERE RaceID = 10 AND DriverID = {driver}"
            ),
        )
    };
    assert_eq!((points(21), points(22)), (26, 18));
    let f2 = |driver: i64| {
        career
            .db()
            .conn
            .query_row(
                "SELECT Points, Position FROM Races_DriverStandings WHERE SeasonID = 2025 AND RaceFormula = 2 \
                 AND DriverID = ?1",
                [driver],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
    };
    assert_eq!(f2(21), (39, 1));
    assert_eq!(f2(22), (26, 2));
    assert_eq!(team_standing(&career, 2025, 11), (57, 1));
    assert_eq!(team_standing(&career, 2025, 12), (46, 2));
    assert_eq!(standing(&career, 2025, 3), (32, 1), "F1 is untouched");
    let season = "Staff_Driver_RaceRecordPerSeason";
    assert_eq!(
        record(&career, season, "StaffID = 21 AND SeasonID = 2025", "TotalWins"),
        1
    );
    assert_eq!(
        record(&career, season, "StaffID = 21 AND SeasonID = 2025", "FirstWin"),
        2025
    );
    assert_eq!(
        record(&career, season, "StaffID = 22 AND SeasonID = 2025", "FirstWin"),
        -1
    );
    assert_eq!(
        record(
            &career,
            "Staff_Driver_RaceRecordSinceGameStart",
            "StaffID = 21 AND Formula = 2",
            "TotalWins"
        ),
        1
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_season_from_before_the_career_moves_the_records_of_whole_careers() {
    let (mut career, t) = open("race-before");
    career
        .rewrite(
            1,
            Session::Race,
            1,
            &finish(&[(1, false), (2, false), (4, false), (3, false)]),
            None,
        )
        .unwrap();
    let before = "Staff_Driver_RaceRecordBeforeGameStart";
    assert_eq!(record(&career, before, "StaffID = 1", "TotalWins"), 104);
    assert_eq!(record(&career, before, "StaffID = 1", "LastWin"), 2023);
    assert_eq!(record(&career, before, "StaffID = 1", "FirstWin"), 2007);
    assert_eq!(record(&career, before, "StaffID = 2", "TotalWins"), 4);
    assert_eq!(
        record(&career, before, "StaffID = 2", "LastWin"),
        2023,
        "his other wins are years the save no longer has: the last one stays"
    );
    assert_eq!(standing(&career, 2023, 1), (25, 1));
    assert_eq!(standing(&career, 2023, 2), (19, 2));
    assert_eq!(
        record(&career, before, "StaffID = 1", "TotalChampionshipWins"),
        8,
        "the 2023 title moved"
    );
    assert_eq!(record(&career, before, "StaffID = 2", "TotalChampionshipWins"), 0);
    assert_eq!(
        record(
            &career,
            "Countries_RaceRecord",
            "CountryID = 1",
            "TotalChampionships"
        ),
        11
    );
    assert_eq!(
        record(
            &career,
            "Countries_RaceRecord",
            "CountryID = 2",
            "TotalChampionships"
        ),
        0
    );
    assert_eq!(
        record(
            &career,
            "Staff_Driver_RaceRecordSinceGameStart",
            "StaffID = 1",
            "TotalWins"
        ),
        1,
        "the career's records are untouched"
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_finished_seasons_points_crown_a_new_champion() {
    let (mut career, t) = open("race-standing");
    career.set_standing(2024, 1, false, 2, 30).unwrap();
    assert_eq!(standing(&career, 2024, 2), (30, 1));
    assert_eq!(standing(&career, 2024, 1), (25, 2));
    let since = "Staff_Driver_RaceRecordSinceGameStart";
    assert_eq!(record(&career, since, "StaffID = 2", "TotalChampionshipWins"), 1);
    assert_eq!(record(&career, since, "StaffID = 2", "BestChampionPlace"), 1);
    assert_eq!(record(&career, since, "StaffID = 1", "TotalChampionshipWins"), 0);
    assert_eq!(record(&career, since, "StaffID = 1", "BestChampionPlace"), 2);
    assert_eq!(
        record(
            &career,
            "Staff_Driver_RaceRecordPerSeason",
            "StaffID = 2 AND SeasonID = 2024",
            "BestChampionPlace"
        ),
        1
    );
    career.set_standing(2024, 1, true, 2, 50).unwrap();
    assert_eq!(team_standing(&career, 2024, 2), (50, 1));
    assert_eq!(
        record(
            &career,
            "Teams_RaceRecordSinceGameStart",
            "TeamID = 2",
            "TotalConstructorChampionshipWins"
        ),
        1
    );
    assert_eq!(
        record(
            &career,
            "Teams_RaceRecordSinceGameStart",
            "TeamID = 1",
            "BestConstructorChampionshipPlace"
        ),
        2
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn one_points_cell_is_followed_like_a_whole_new_order() {
    let (mut career, t) = open("race-cell");
    let rowid = int(
        &career,
        "SELECT rowid FROM Races_Results WHERE RaceID = 10 AND FinishingPos = 3",
    );
    career
        .apply(&[Edit {
            table: "Races_Results".into(),
            rowid,
            column: "Points".into(),
            value: Cell::Int(40),
        }])
        .unwrap();
    assert_eq!(standing(&career, 2025, 2), (46, 1));
    assert_eq!(team_standing(&career, 2025, 1), (73, 1));
    assert_eq!(
        record(
            &career,
            "Staff_Driver_RaceRecordPerSeason",
            "StaffID = 2 AND SeasonID = 2025",
            "TotalPointsScored"
        ),
        40
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_rewrite_that_doesnt_fit_the_session_changes_nothing() {
    let (mut career, t) = open("race-refused");
    let err = career
        .rewrite(
            10,
            Session::Race,
            1,
            &finish(&[(1, false), (3, false), (2, false)]),
            None,
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing Oscar Piastri"), "{err}");
    assert!(
        career
            .rewrite(
                10,
                Session::Race,
                1,
                &finish(&[(1, false), (1, false), (2, false), (4, false)]),
                None
            )
            .is_err()
    );
    assert!(
        career
            .rewrite(11, Session::Race, 1, &finish(&[(1, false)]), None)
            .unwrap_err()
            .to_string()
            .contains("isn't over")
    );
    assert!(career.rewrite(10, Session::Race, 2, &[], None).is_err());
    assert!(career.changes().is_empty());
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn a_classification_reads_with_names_and_the_fastest_lap() {
    let (career, t) = open("race-read");
    let c = career.classification(10, Session::Race, 1).unwrap();
    assert_eq!(c.track, "Bahrain");
    assert_eq!(c.fastest, Some(1));
    assert_eq!(
        c.entries
            .iter()
            .map(|e| (e.pos, e.name.as_str(), e.points, e.dnf))
            .collect::<Vec<_>>(),
        [
            (1, "Lando Norris", 25, false),
            (2, "Lewis Hamilton", 19, false),
            (3, "Charles Leclerc", 15, false),
            (4, "Oscar Piastri", 0, true)
        ]
    );
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn the_weather_director_sets_one_day_and_keeps_the_rain_flag_in_step() {
    let (mut career, t) = open("weather-day");
    let season = career.weather().unwrap();
    assert_eq!(season.iter().map(|w| w.round).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(season[1].skies[1].wet, "Jeddah's qualifying is wet");
    career.set_weather(11, Slot::Race, Some(32), Some(17.5)).unwrap();
    assert_eq!(
        int(&career, "SELECT WeatherStateRace FROM Races WHERE RaceID = 11"),
        32
    );
    assert_eq!(real(&career, "SELECT RainRace FROM Races WHERE RaceID = 11"), 1.0);
    assert_eq!(
        real(&career, "SELECT TemperatureRace FROM Races WHERE RaceID = 11"),
        17.5
    );
    assert!(
        career
            .changes()
            .iter()
            .any(|c| c.label == "Round 2 Jeddah: race weather")
    );
    assert!(career.set_weather(10, Slot::Race, Some(1), None).is_err());
    assert!(career.set_weather(11, Slot::Race, Some(3), None).is_err());
    std::fs::remove_dir_all(&t).ok();
}

#[test]
fn weather_presets_change_only_the_races_to_come() {
    let (mut career, t) = open("weather-preset");
    career.weather_preset(Preset::Dry, &[], 0).unwrap();
    assert_eq!(
        int(
            &career,
            "SELECT WeatherStateQualifying FROM Races WHERE RaceID = 11"
        ),
        2
    );
    assert_eq!(
        real(&career, "SELECT RainQualifying FROM Races WHERE RaceID = 11"),
        0.0
    );
    career.weather_preset(Preset::WetQualifying, &[12], 0).unwrap();
    assert_eq!(
        int(
            &career,
            "SELECT WeatherStateQualifying FROM Races WHERE RaceID = 12"
        ),
        16
    );
    assert_eq!(
        int(
            &career,
            "SELECT WeatherStateQualifying FROM Races WHERE RaceID = 11"
        ),
        2
    );
    assert_eq!(
        int(&career, "SELECT WeatherStateRace FROM Races WHERE RaceID = 10"),
        1
    );

    let rolled = |name: &str| {
        let (mut c, t) = open(name);
        c.weather_preset(Preset::Reroll, &[], 7).unwrap();
        let out: Vec<(i64, f64)> = c
            .weather()
            .unwrap()
            .iter()
            .flat_map(|w| {
                w.skies
                    .iter()
                    .map(|s| (s.state, s.temperature))
                    .collect::<Vec<_>>()
            })
            .collect();
        std::fs::remove_dir_all(&t).ok();
        out
    };
    let (a, b) = (rolled("weather-roll-a"), rolled("weather-roll-b"));
    assert_eq!(a, b, "one seed rolls one plan");
    assert!(a[3..6].iter().all(|(_, t)| (25.0..=32.0).contains(t)), "{a:?}");
    std::fs::remove_dir_all(&t).ok();
}

/// Real saves: a swap of the first two places of every season's latest race that the save still has, then the
/// swap back. Standings that added up before still add up after the first, every championship stays in order, and
/// every counter is back after the second (and the places, where ties go by results the save has).
#[test]
fn real_saves_rewrite_history_and_back() {
    let dirs: Vec<String> = ["SWOFTY_F1M_SAVES", "SWOFTY_F1M_SAMPLES"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .collect();
    if dirs.is_empty() {
        eprintln!("skipped: set SWOFTY_F1M_SAVES or SWOFTY_F1M_SAMPLES to a folder of F1 Manager 2024 saves");
        return;
    }
    let t = temp("race-real");
    for dir in dirs {
        for listed in saves::list(Path::new(&dir)) {
            let path = t.join(listed.path.file_name().unwrap());
            std::fs::copy(&listed.path, &path).unwrap();
            let mut career = Career::open(&path).unwrap();
            let start = int(&career, "SELECT min(StartSeason) FROM Player_Record");
            let races: Vec<(i64, i64)> = career
                .db()
                .conn
                .prepare(
                    "SELECT x.Season, max(x.RaceID) FROM Races_Results x JOIN Races r ON r.RaceID = x.RaceID \
                     WHERE r.State = 2 GROUP BY x.Season",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert!(!races.is_empty(), "{}: no race results", listed.name);
            for (season, race) in races {
                let at = format!("{} {season} race {race}", listed.name);
                let sums = |c: &Career| adds_up(c, season);
                let added_up = sums(&career);
                let before = career.classification(race, Session::Race, 1).unwrap();
                let mut order: Vec<Finish> = before
                    .entries
                    .iter()
                    .map(|e| Finish {
                        driver: e.driver,
                        dnf: e.dnf,
                    })
                    .collect();
                if order.len() < 2 || order[1].dnf {
                    continue;
                }
                order.swap(0, 1);
                let mark = career.changes().len();
                career
                    .rewrite(race, Session::Race, 1, &order, None)
                    .unwrap_or_else(|e| panic!("{at}: {e}"));
                if added_up {
                    assert!(sums(&career), "{at}: the standings no longer add up");
                }
                assert_eq!(out_of_order(&career), 0, "{at}: a championship is out of order");
                let after = career.classification(race, Session::Race, 1).unwrap();
                assert_eq!(after.entries[0].driver, before.entries[1].driver, "{at}");
                order.swap(0, 1);
                career
                    .rewrite(race, Session::Race, 1, &order, before.fastest)
                    .unwrap_or_else(|e| panic!("{at}: back: {e}"));
                let firsts: HashMap<(String, i64, String), Cell> = career.changes()[mark..]
                    .iter()
                    .rev()
                    .map(|c| {
                        (
                            (c.edit.table.clone(), c.edit.rowid, c.edit.column.clone()),
                            c.before.clone(),
                        )
                    })
                    .collect();
                for ((table, rowid, column), was) in firsts {
                    let counter = column.starts_with("Total")
                        || ["Points", "DriverID", "TeamID", "LastPointsChange"].contains(&column.as_str())
                        || (column == "Position" && season >= start);
                    if counter {
                        let now = career.db().cell(&table, rowid, &column).unwrap();
                        assert_eq!(now, was, "{at}: {table} row {rowid} {column} isn't back");
                    }
                }
                assert_eq!(
                    career.classification(race, Session::Race, 1).unwrap(),
                    before,
                    "{at}"
                );
            }
            career.save(&t.join("data")).unwrap();
            Career::open(&path).unwrap();
        }
    }
    std::fs::remove_dir_all(&t).ok();
}

/// Whether every F1 driver's points in a season of the career are the sum of his results that season.
fn adds_up(career: &Career, season: i64) -> bool {
    let start = int(career, "SELECT min(StartSeason) FROM Player_Record");
    if season < start {
        return false;
    }
    let off = int(
        career,
        &format!(
            "SELECT count(*) FROM Races_DriverStandings ds WHERE ds.SeasonID = {season} AND ds.RaceFormula = 1 \
             AND ds.Points <> coalesce((SELECT sum(Points) FROM Races_Results x WHERE x.Season = {season} \
               AND x.DriverID = ds.DriverID), 0) \
             + coalesce((SELECT sum(ChampionshipPoints) FROM Races_SprintResults x WHERE x.SeasonID = {season} \
               AND x.DriverID = ds.DriverID AND x.RaceFormula = 1), 0) \
             + coalesce((SELECT sum(ChampionshipPoints) FROM Races_QualifyingResults x WHERE x.SeasonID = {season} \
               AND x.DriverID = ds.DriverID AND x.RaceFormula = 1), 0)"
        ),
    );
    off == 0
}

/// How many pairs of holders in a championship have the one with fewer points ahead.
fn out_of_order(career: &Career) -> i64 {
    let pairs = |t: &str| {
        int(
            career,
            &format!(
                "SELECT count(*) FROM {t} a JOIN {t} b ON a.SeasonID = b.SeasonID \
                 AND coalesce(a.RaceFormula, 1) = coalesce(b.RaceFormula, 1) \
                 AND a.Position < b.Position AND a.Points < b.Points"
            ),
        )
    };
    pairs("Races_DriverStandings") + pairs("Races_TeamStandings")
}
