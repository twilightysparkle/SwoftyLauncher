use std::path::PathBuf;

use super::*;
use crate::games::f1_manager_24::saves::tests::{career_file, temp};

/// Real career saves to edit: a folder of `.sav` files, as in the saves tests.
const REAL: &str = "SWOFTY_F1M_SAVES";

/// The tables the sections read, cut down to the columns they use, with a season of two teams.
const SCHEMA: &str = "
PRAGMA page_size = 4096;
CREATE TABLE Countries (CountryID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL, EnumName TEXT NOT NULL);
CREATE TABLE Seasons (SeasonID INTEGER PRIMARY KEY NOT NULL);
CREATE TABLE Teams (Formula INTEGER NOT NULL DEFAULT 1, TeamID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
  TeamName TEXT NOT NULL, TeamNameLocKey TEXT NOT NULL, IsCustomTeam INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Player (FirstName TEXT, LastName TEXT, TeamID INTEGER REFERENCES Teams (TeamID));
CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
CREATE TABLE Board_Confidence (Season INTEGER PRIMARY KEY NOT NULL, Confidence INTEGER NOT NULL,
  FOREIGN KEY (Season) REFERENCES Seasons (SeasonID));
CREATE TABLE Finance_TeamBalance (TeamID INTEGER UNIQUE NOT NULL, Balance bigint(20) NOT NULL,
  FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Staff_Enum_StaffType (StaffType INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Staff_Enum_PerformanceStatTypes (Value INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY NOT NULL, FirstName TEXT NOT NULL, LastName TEXT NOT NULL,
  CountryID INTEGER NOT NULL REFERENCES Countries (CountryID), DOB INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY NOT NULL REFERENCES Staff_BasicData (StaffID),
  StaffType INTEGER NOT NULL REFERENCES Staff_Enum_StaffType (StaffType), RetirementAge INTEGER NOT NULL DEFAULT 60,
  Retired INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Staff_DriverData (StaffID INTEGER PRIMARY KEY NOT NULL REFERENCES Staff_GameData (StaffID),
  Improvability INTEGER NOT NULL DEFAULT 50, Aggression INTEGER NOT NULL DEFAULT 50,
  DriverCode TEXT NOT NULL, Marketability INTEGER NOT NULL DEFAULT 50, HasSuperLicense INTEGER NOT NULL DEFAULT 0,
  AssignedCarNumber INTEGER DEFAULT NULL);
CREATE TABLE Staff_RaceEngineerDriverAssignments (RaceEngineerID INTEGER NOT NULL, DriverID INTEGER NOT NULL,
  DaysTogether INTEGER NOT NULL DEFAULT 0, RelationshipLevel decimal (8, 3) NOT NULL DEFAULT 0.0,
  IsCurrentAssignment INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (DriverID, RaceEngineerID),
  FOREIGN KEY (DriverID) REFERENCES Staff_DriverData (StaffID), FOREIGN KEY (RaceEngineerID) REFERENCES Staff_GameData (StaffID));
CREATE TABLE Staff_DriverNumbers (Number INTEGER PRIMARY KEY NOT NULL, CurrentHolder INTEGER DEFAULT NULL,
  FOREIGN KEY (CurrentHolder) REFERENCES Staff_DriverData (StaffID) ON DELETE SET NULL);
CREATE TABLE Staff_State (StaffID INTEGER PRIMARY KEY NOT NULL REFERENCES Staff_GameData (StaffID),
  Mentality INTEGER NOT NULL DEFAULT 50);
CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0,
  TeamID INTEGER NOT NULL, PosInTeam INTEGER NOT NULL, EndSeason INTEGER NOT NULL DEFAULT 2025,
  Salary INTEGER NOT NULL DEFAULT 100000, PRIMARY KEY (StaffID, ContractType, TeamID),
  FOREIGN KEY (StaffID) REFERENCES Staff_GameData (StaffID), FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Staff_PerformanceStats (StaffID INTEGER NOT NULL, StatID INTEGER NOT NULL, Val INTEGER NOT NULL,
  Max INTEGER NOT NULL DEFAULT 100, PRIMARY KEY (StaffID, StatID),
  FOREIGN KEY (StaffID) REFERENCES Staff_GameData (StaffID),
  FOREIGN KEY (StatID) REFERENCES Staff_Enum_PerformanceStatTypes (Value));
CREATE TABLE Building_Enum_Types (Type INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Building_Enum_States (State INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Buildings (BuildingID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, Type INTEGER NOT NULL,
  Name TEXT NOT NULL, UpgradeLevel INTEGER NOT NULL DEFAULT 0, FOREIGN KEY (Type) REFERENCES Building_Enum_Types (Type));
CREATE TABLE Buildings_HQ (BuildingID INTEGER NOT NULL, BuildingType INTEGER NOT NULL, TeamID INTEGER NOT NULL,
  DegradationValue decimal (4, 3) NOT NULL DEFAULT (1), BuildingState INTEGER NOT NULL, WorkDone INTEGER DEFAULT NULL,
  PRIMARY KEY (BuildingType, TeamID), FOREIGN KEY (BuildingID) REFERENCES Buildings (BuildingID),
  FOREIGN KEY (BuildingState) REFERENCES Building_Enum_States (State), FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Parts_Enum_Type (Value INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Parts_Enum_Stats (Value INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Parts_Designs (DesignID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, PartType INTEGER NOT NULL,
  BuildWorkMax INTEGER NOT NULL DEFAULT 2000, DesignNumber INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL,
  FOREIGN KEY (TeamID) REFERENCES Teams (TeamID), FOREIGN KEY (PartType) REFERENCES Parts_Enum_Type (Value));
CREATE TABLE Parts_Designs_StatValues (DesignID INTEGER NOT NULL, PartStat INTEGER NOT NULL,
  Value decimal (8, 4) NOT NULL, UnitValue decimal (8, 4) NOT NULL DEFAULT 0.0, PRIMARY KEY (DesignID, PartStat),
  FOREIGN KEY (DesignID) REFERENCES Parts_Designs (DesignID), FOREIGN KEY (PartStat) REFERENCES Parts_Enum_Stats (Value));
CREATE TABLE Parts_Items (ItemID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, DesignID INTEGER NOT NULL,
  BuildWork INTEGER NOT NULL DEFAULT 0, Condition decimal (7, 6) NOT NULL DEFAULT 1.0,
  ManufactureNumber INTEGER NOT NULL DEFAULT 0, AssociatedCar INTEGER DEFAULT NULL,
  FOREIGN KEY (DesignID) REFERENCES Parts_Designs (DesignID));
CREATE TABLE Parts_CarLoadout (TeamID INTEGER NOT NULL, LoadoutID INTEGER NOT NULL, PartType INTEGER NOT NULL,
  DesignID INTEGER DEFAULT NULL, ItemID INTEGER DEFAULT NULL, PRIMARY KEY (TeamID, LoadoutID, PartType),
  FOREIGN KEY (DesignID) REFERENCES Parts_Designs (DesignID), FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races_Templates (TrackID INTEGER PRIMARY KEY NOT NULL, RainMin decimal (4, 3) NOT NULL,
  RainMax decimal (4, 3) NOT NULL, TemperatureMin decimal (3, 1) NOT NULL, TemperatureMax decimal (3, 1) NOT NULL,
  WeekOfYear INTEGER NOT NULL, WeekendType INTEGER NOT NULL, StartingWeekDay NOT NULL DEFAULT 4,
  FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
CREATE TABLE Races_Enum_WeekendType (Type INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races_Enum_State (State INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, SeasonID INTEGER NOT NULL, Day INTEGER NOT NULL,
  TrackID INTEGER NOT NULL, State INTEGER NOT NULL, RainPractice decimal (4, 3) NOT NULL,
  TemperaturePractice decimal (3, 1) NOT NULL, WeatherStatePractice INTEGER NOT NULL,
  RainQualifying decimal (4, 3) NOT NULL, TemperatureQualifying decimal (3, 1) NOT NULL,
  WeatherStateQualifying INTEGER NOT NULL, RainRace decimal (4, 3) NOT NULL, TemperatureRace decimal (3, 1) NOT NULL,
  WeatherStateRace INTEGER NOT NULL, WeekendType INTEGER NOT NULL DEFAULT 0 REFERENCES Races_Enum_WeekendType (Type),
  FOREIGN KEY (State) REFERENCES Races_Enum_State (State), FOREIGN KEY (SeasonID) REFERENCES Seasons (SeasonID),
  FOREIGN KEY (TrackID) REFERENCES Races_Tracks (TrackID));
CREATE TABLE Regulations_Enum_Changes (ChangeID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL,
  CurrentValue bigint (20) NOT NULL, PreviousValue INTEGER NOT NULL DEFAULT 0, MinValue bigint (20) NOT NULL,
  MaxValue bigint (20) NOT NULL);
CREATE TABLE Parts_Enum_EngineManufacturers (Value INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL,
  TeamID INTEGER NOT NULL, EngineDesignID INTEGER NOT NULL REFERENCES Parts_Designs (DesignID),
  ErsDesignID INTEGER NOT NULL REFERENCES Parts_Designs (DesignID),
  GearboxDesignID INTEGER NOT NULL REFERENCES Parts_Designs (DesignID));
CREATE TABLE Parts_TeamHistory (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, EngineManufacturer INTEGER NOT NULL,
  PRIMARY KEY (SeasonID, TeamID), FOREIGN KEY (EngineManufacturer) REFERENCES Parts_Enum_EngineManufacturers (Value),
  FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Parts_EnginePurchase_MonthlyPayments (TeamID INTEGER NOT NULL REFERENCES Teams (TeamID),
  EngineManufacturerID INTEGER NOT NULL REFERENCES Parts_Enum_EngineManufacturers (Value), MonthsLeft INTEGER);
CREATE TABLE Finance_Transactions (TeamID INTEGER NOT NULL, Day INTEGER NOT NULL DEFAULT 0,
  Value bigint(20) NOT NULL DEFAULT 0, TransactionType INTEGER NOT NULL, Reference INTEGER DEFAULT NULL,
  AffectsCostCap INTEGER DEFAULT 0, FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Seasons_Deadlines (SeasonID INTEGER NOT NULL, DeadlineType INTEGER NOT NULL, Day INTEGER NOT NULL,
  PRIMARY KEY (SeasonID, DeadlineType, Day));
CREATE TABLE Staff_PitCrew_PerformanceStats (TeamID INTEGER NOT NULL, StatID INTEGER NOT NULL,
  Val decimal (4, 1) NOT NULL, MonthStartVal DECIMAL (4, 1) NOT NULL, PRIMARY KEY (TeamID, StatID),
  FOREIGN KEY (StatID) REFERENCES Staff_Enum_PerformanceStatTypes (Value), FOREIGN KEY (TeamID) REFERENCES Teams (TeamID));
CREATE TABLE Races_Results (Season INTEGER NOT NULL, RaceID INTEGER NOT NULL, FinishingPos INTEGER NOT NULL,
  DriverID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Points INTEGER NOT NULL, DNF INTEGER NOT NULL,
  StartingPos INTEGER NOT NULL, FOREIGN KEY (RaceID) REFERENCES Races (RaceID));
CREATE TABLE Races_DriverStandings (SeasonID INTEGER NOT NULL, DriverID INTEGER NOT NULL, Points INTEGER NOT NULL,
  Position INTEGER NOT NULL, RaceFormula INTEGER NOT NULL DEFAULT 1, PRIMARY KEY (SeasonID, DriverID, RaceFormula));
CREATE TABLE Races_TeamStandings (SeasonID INTEGER NOT NULL, TeamID INTEGER NOT NULL, Points INTEGER NOT NULL,
  Position INTEGER NOT NULL, RaceFormula INTEGER DEFAULT 1, PRIMARY KEY (TeamID, SeasonID));
CREATE TABLE Staff_Driver_RaceRecordBeforeGameStart (StaffID INTEGER NOT NULL, Formula INTEGER NOT NULL,
  FirstRace INTEGER, TotalStarts INTEGER NOT NULL DEFAULT 0, TotalWins INTEGER NOT NULL DEFAULT 0,
  TotalPodiums INTEGER NOT NULL DEFAULT 0, TotalPoles INTEGER NOT NULL DEFAULT 0,
  TotalPointsScored INTEGER NOT NULL DEFAULT 0, TotalFastestLaps INTEGER NOT NULL DEFAULT 0,
  TotalSprintWins INTEGER NOT NULL DEFAULT 0, BestChampionPlace INTEGER, TotalChampionshipWins INTEGER NOT NULL DEFAULT 0);
CREATE TABLE Staff_Driver_RaceRecordSinceGameStart (StaffID INTEGER NOT NULL, Formula INTEGER NOT NULL,
  FirstRace INTEGER, TotalStarts INTEGER NOT NULL DEFAULT 0, TotalWins INTEGER NOT NULL DEFAULT 0,
  TotalPodiums INTEGER NOT NULL DEFAULT 0, TotalPoles INTEGER NOT NULL DEFAULT 0,
  TotalPointsScored INTEGER NOT NULL DEFAULT 0, TotalFastestLaps INTEGER NOT NULL DEFAULT 0,
  TotalSprintWins INTEGER NOT NULL DEFAULT 0, BestChampionPlace INTEGER, TotalChampionshipWins INTEGER NOT NULL DEFAULT 0);

INSERT INTO Countries VALUES (1, '[Nationality_UnitedKingdom]', 'UnitedKingdom'), (2, '[Nationality_Monaco]', 'Monaco');
INSERT INTO Seasons VALUES (2024), (2025);
INSERT INTO Teams VALUES (1, 1, 'Ferrari', '[TeamName_F1_Ferrari]', 0), (1, 2, 'McLaren', '[TeamName_F1_McLaren]', 0),
  (2, 3, 'Prema', '[TeamName_F2_Prema]', 0);
INSERT INTO Player VALUES ('Jo', 'Manager', 2);
INSERT INTO Player_State VALUES (45737, 2025);
INSERT INTO Board_Confidence VALUES (2025, 80);
INSERT INTO Finance_TeamBalance VALUES (1, 1000000), (2, 2898454);
INSERT INTO Staff_Enum_StaffType VALUES (0, 'Driver'), (2, 'RaceEngineer');
INSERT INTO Staff_Enum_PerformanceStatTypes VALUES (2, 'Cornering'), (3, 'Braking'), (25, 'Feedback'),
  (32, 'FrontAndRearJacks'), (35, 'CarRelease');
INSERT INTO Staff_BasicData VALUES
  (1, '[StaffName_Forename_Male_Lewis]', '[StaffName_Surname_Hamilton]', 1, 31054),
  (2, '[StaffName_Forename_Male_Charles]', '[StaffName_Surname_Leclerc]', 2, 35719),
  (3, '[StaffName_Forename_Male_Lando]', '[StaffName_Surname_Norris]', 1, 36459),
  (4, '[StaffName_Forename_Male_Oscar]', '[StaffName_Surname_Piastri]', 1, 36975),
  (5, '[StaffName_Forename_Male_Free]', '[StaffName_Surname_Agent]', 1, 37000),
  (6, '[StaffName_Forename_Male_Pete]', '[StaffName_Surname_Engineer]', 1, 30000);
INSERT INTO Staff_GameData VALUES (1, 0, 42, 0), (2, 0, 35, 0), (3, 0, 36, 0), (4, 0, 36, 0), (5, 0, 36, 0), (6, 2, 60, 0);
INSERT INTO Staff_DriverData VALUES (1, 5, 55, '[DriverCode_Ham]', 97, 1, 2), (2, 45, 32, '[DriverCode_Lec]', 93, 1, 1),
  (3, 40, 50, '[DriverCode_Nor]', 90, 1, 1), (4, 60, 40, '[DriverCode_Pia]', 85, 1, 2),
  (5, 50, 50, '[DriverCode_Age]', 10, 0, NULL);
INSERT INTO Staff_DriverNumbers VALUES (0, NULL), (1, NULL), (4, 3), (7, NULL), (9, NULL), (16, 2), (44, 1), (81, 4);
INSERT INTO Staff_RaceEngineerDriverAssignments VALUES (6, 3, 300, 80, 1), (6, 1, 20, 10, 0);
INSERT INTO Staff_State VALUES (1, 40), (2, 62), (3, 50), (4, 50), (5, 50), (6, 50);
INSERT INTO Staff_Contracts VALUES (1, 0, 1, 2, 2026, 50000000), (2, 0, 1, 1, 2026, 19500000),
  (3, 0, 2, 1, 2027, 20000000), (4, 0, 2, 2, 2026, 10000000), (6, 0, 2, 1, 2026, 900000),
  (2, 3, 2, 1, 2029, 30000000);
INSERT INTO Staff_PerformanceStats VALUES (1, 2, 93, 100), (1, 3, 95, 100), (2, 2, 90, 100), (2, 3, 88, 100),
  (3, 2, 91, 100), (3, 3, 89, 100), (4, 2, 88, 100), (4, 3, 87, 100), (5, 2, 50, 100), (5, 3, 50, 100), (6, 25, 70, 100);
INSERT INTO Building_Enum_Types VALUES (1, 'Weather Centre'), (2, 'Design Centre');
INSERT INTO Building_Enum_States VALUES (1, 'Constructing'), (2, 'Open');
INSERT INTO Buildings VALUES (10, 1, '[Building_Weather0]', 0), (11, 1, '[Building_Weather1]', 1),
  (12, 1, '[Building_Weather2]', 2), (20, 2, '[Building_Design1]', 1), (21, 2, '[Building_Design2]', 2);
INSERT INTO Buildings_HQ VALUES (11, 1, 1, 0.5, 2, NULL), (20, 2, 1, 0.9, 2, NULL), (12, 1, 2, 0.99, 2, NULL),
  (21, 2, 2, 1.0, 2, NULL);
INSERT INTO Parts_Enum_Type VALUES (0, 'Engine'), (1, 'ERS'), (2, 'Gearbox'), (4, 'FrontWing');
INSERT INTO Parts_Enum_Stats VALUES (7, 'LowSpeedDownforce'), (10, 'Power'), (11, 'DEPRECATED_PerformanceThreshold'),
  (15, 'Durability');
INSERT INTO Parts_Designs VALUES (1, 0, 2000, 1, 1), (2, 4, 500, 1, 1), (3, 0, 2000, 1, 2), (4, 4, 500, 2, 2),
  (5, 4, 500, 3, 2), (6, 1, 2000, 1, 1), (7, 2, 2000, 1, 1), (8, 1, 2000, 1, 2), (9, 2, 2000, 1, 2),
  (10, 0, 2000, 1, 3), (11, 1, 2000, 1, 3), (12, 2, 2000, 1, 3);
INSERT INTO Parts_Designs_StatValues VALUES (1, 10, 500, 90), (3, 10, 750, 95), (2, 7, 498.2, 4.0),
  (4, 7, 548.0, 4.1), (5, 7, 597.8, 4.2), (1, 11, 1000, 85), (6, 15, 600, 60), (7, 15, 400, 55), (8, 15, 100, 50),
  (9, 15, 200, 52), (10, 10, 1000, 100), (11, 15, 700, 70), (12, 15, 650, 68);
INSERT INTO Parts_Items VALUES (1, 1, 2000, 0.8, 1, 1), (2, 2, 500, 1.0, 1, 1), (3, 4, 500, 0.5, 1, 1),
  (4, 4, 100, 1.0, 2, NULL);
INSERT INTO Parts_CarLoadout VALUES (1, 1, 0, 1, 1), (1, 1, 4, 2, 2), (2, 1, 0, 3, NULL), (2, 1, 4, 4, 3),
  (1, 1, 1, 6, NULL), (1, 1, 2, 7, NULL), (2, 1, 1, 8, NULL), (2, 1, 2, 9, NULL);
INSERT INTO Races_Tracks VALUES (1, 'AlbertPark'), (2, 'Bahrain'), (6, 'Monaco'), (8, 'PaulRicard'), (10, 'Silverstone'),
  (11, 'Jeddah');
INSERT INTO Races_Templates VALUES (1, 0.2, 0.2, 10, 31, 11, 0, 4), (2, 0, 0, 20, 30, 10, 0, 4), (6, 0.1, 0.1, 20, 26, 20, 0, 4),
  (10, 0.4, 0.4, 15, 24, 13, 1, 4), (11, 0, 0, 23, 32, 9, 0, 3);
INSERT INTO Races_Enum_WeekendType VALUES (0, 'Normal'), (1, 'Sprint');
INSERT INTO Races_Enum_State VALUES (0, 'Pending'), (1, 'InProgress'), (2, 'Complete');
INSERT INTO Races VALUES (1, 2025, 45725, 2, 2, 0, 30, 0, 0, 30, 0, 0, 30, 0, 0),
  (2, 2025, 45739, 1, 0, 0.1, 22, 1, 0.2, 21, 1, 0.3, 20, 2, 0),
  (3, 2025, 45753, 10, 0, 0.5, 18, 4, 0.5, 18, 4, 0.5, 18, 4, 1),
  (4, 2024, 45400, 1, 2, 0, 20, 0, 0, 20, 0, 0, 20, 0, 0);
INSERT INTO Regulations_Enum_Changes VALUES (2, 'SpendingCap', 139200000, 139200000, 125000000, 175000000),
  (3, 'EngineLimit', 4, 4, 2, 6);
INSERT INTO Parts_Enum_EngineManufacturers VALUES (1, 'Ferrari', 1, 1, 6, 7), (2, 'Mercedes', 99, 10, 11, 12);
INSERT INTO Parts_TeamHistory VALUES (2025, 1, 1), (2025, 2, 2), (2024, 2, 2);
INSERT INTO Parts_EnginePurchase_MonthlyPayments VALUES (1, 1, 4), (2, 2, 4);
INSERT INTO Finance_Transactions VALUES (1, 45700, -1000000, 1, NULL, 1), (1, 45710, -500000, 1, NULL, 1),
  (1, 45710, 999, 2, NULL, 0), (1, 45711, 5750000, 0, 1, 1), (2, 45720, -2000000, 1, NULL, 1), (2, 45000, -7, 1, NULL, 1);
INSERT INTO Seasons_Deadlines VALUES (2025, 1, 45658), (2025, 2, 46022);
INSERT INTO Staff_PitCrew_PerformanceStats VALUES (1, 32, 72.5, 72.5), (1, 35, 60, 60), (2, 32, 80, 80), (2, 35, 70, 70);
INSERT INTO Races_Results VALUES (2025, 1, 1, 3, 2, 26, 0, 1), (2025, 1, 2, 2, 1, 18, 0, 2), (2025, 1, 3, 1, 1, 15, 0, 3),
  (2025, 1, 4, 4, 2, 0, 1, 4);
INSERT INTO Races_DriverStandings VALUES (2025, 3, 26, 1, 1), (2025, 2, 18, 2, 1), (2025, 1, 15, 3, 1), (2025, 4, 0, 4, 1);
INSERT INTO Races_TeamStandings VALUES (2025, 1, 33, 1, 1), (2025, 2, 26, 2, 1);
INSERT INTO Staff_Driver_RaceRecordBeforeGameStart VALUES (1, 1, 2007, 311, 103, 197, 103, 4406, 61, 0, 1, 7);
INSERT INTO Staff_Driver_RaceRecordSinceGameStart VALUES (1, 1, 2024, 36, 0, 6, 1, 259, 1, 0, 7, 0),
  (3, 1, 2019, 100, 5, 20, 3, 1000, 6, 1, 2, 0);
CREATE TABLE Teams_RaceRecordBeforeGameStart (TeamID INTEGER PRIMARY KEY NOT NULL, FirstRace INTEGER, FirstWin INTEGER,
  LastWin INTEGER, TotalDriverPoles INTEGER, TotalDriverWins INTEGER, TotalDriverPodiums INTEGER,
  TotalDriverPoints INTEGER, TotalDriverFastestLaps INTEGER, TotalDriverStarts INTEGER,
  TotalDriverChampionshipWins INTEGER, TotalConstructorChampionshipWins INTEGER);
CREATE TABLE Teams_RaceRecordSinceGameStart (TeamID INTEGER PRIMARY KEY NOT NULL, TotalDriverWins INTEGER,
  TotalConstructorChampionshipWins INTEGER);
INSERT INTO Teams_RaceRecordBeforeGameStart VALUES (1, 1950, 1951, 2019, 230, 238, 773, 9305, 254, 1032, 15, 16),
  (2, 1966, 1968, 2021, 156, 183, 495, 6000, 160, 900, 12, 8);
INSERT INTO Teams_RaceRecordSinceGameStart VALUES (1, 2, 1);
CREATE TABLE Parts_Enum_DevSpeeds (Value INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
INSERT INTO Parts_Enum_DevSpeeds VALUES (0, 'Normal'), (1, 'Rushed');
CREATE TABLE Teams_PriorityList_Setting_DevelopCarPartData (Value INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
  AverageValue INTEGER NOT NULL, Speed INTEGER NOT NULL);
CREATE TABLE Teams_PriorityList_Setting_DevelopBuildingData (Value INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
  BuildingType INTEGER NOT NULL, Level INTEGER NOT NULL, DegrationThreshold decimal(3,2) DEFAULT NULL);
CREATE TABLE Teams_PriorityList_Setting_DevelopStaffData (Value INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
  StaffType INTEGER NOT NULL, MinAverage INTEGER NOT NULL);
CREATE TABLE Teams_PriorityList (Value INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, FeatureTypes INTEGER NOT NULL,
  NodeExecutionBehaviour INTEGER NOT NULL, DevelopCarPartSettingsID INTEGER DEFAULT NULL,
  DevelopBuildingSettingsID INTEGER DEFAULT NULL, DevelopStaffSettingsID INTEGER DEFAULT NULL);
INSERT INTO Teams_PriorityList_Setting_DevelopCarPartData VALUES (1, 500, 0);
INSERT INTO Teams_PriorityList_Setting_DevelopBuildingData VALUES (1, 2, 5, 0.2);
INSERT INTO Teams_PriorityList_Setting_DevelopStaffData VALUES (1, 0, 50);
INSERT INTO Teams_PriorityList VALUES (1, 4, 1, NULL, NULL, 1), (2, 3, 1, NULL, 1, NULL), (3, 5, 2, NULL, NULL, NULL),
  (4, 1, 1, 1, NULL, NULL);
";

pub(crate) fn fixture_db() -> Vec<u8> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = temp(&format!(
        "fixture-db-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let path = t.join("career.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    // Each statement is a transaction of its own, and waiting for the disk after each takes seconds on Windows.
    conn.execute_batch("PRAGMA synchronous = OFF").unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    drop(conn);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&t).ok();
    bytes
}

pub(crate) fn fixture(name: &str) -> (PathBuf, PathBuf) {
    let t = temp(name);
    let path = t.join("save0.sav");
    let db = fixture_db();
    std::fs::write(&path, career_file([&db, b"older".as_slice(), b"oldest"])).unwrap();
    (t.join("data"), path)
}

fn cell<'a>(view: &'a View, row: i64, field: &str) -> &'a CellView {
    &view.row(row).unwrap().cells[view.field(field).unwrap()]
}

#[test]
fn every_section_reads_the_fixture() {
    let (_, path) = fixture("sections");
    let career = Career::open(&path).unwrap();
    for s in sections::list() {
        let view = career.view(s.id).unwrap();
        assert_eq!(view.title, s.title);
        assert_eq!(view.id, s.id);
        assert!(
            !view.rows.is_empty() || ["chiefs", "aero", "directors"].contains(&s.id),
            "{} has no rows",
            s.id
        );
    }
    let drivers = career.view("drivers").unwrap();
    assert_eq!(drivers.rows.len(), 5);
    assert_eq!(drivers.rows[0].label, "Charles Leclerc");
    assert_eq!(cell(&drivers, 1, "first").text, "Lewis");
    assert_eq!(cell(&drivers, 1, "code").text, "HAM");
    assert_eq!(cell(&drivers, 1, "country").text, "United Kingdom");
    assert_eq!(cell(&drivers, 1, "born").text, "1985-01-07");
    assert_eq!(cell(&drivers, 1, "age").text, "40");
    assert_eq!(cell(&drivers, 1, "team").text, "Ferrari");
    assert_eq!(cell(&drivers, 1, "salary").text, "$50,000,000");
    assert_eq!(cell(&drivers, 1, "stat2").value, Cell::Int(93));
    assert_eq!(drivers.fields[drivers.field("stat2").unwrap()].label, "Cornering");
    assert_eq!(names::stat(9, "Acceleration"), "Reactions");
    assert_eq!(names::stat(13, "Friendliness"), "Communication");
    assert_eq!(names::stat(99, "SomeNewStat"), "Some New Stat");
    assert_eq!(names::crew_stat(41, "WheelOff"), "Used Tyres Off");
    assert!(
        cell(&drivers, 5, "team").target.is_none(),
        "a free agent has no contract to edit"
    );
    assert!(drivers.field("stat25").is_none());
    assert_eq!(cell(&drivers, 2, "next_team").text, "McLaren");
    assert_eq!(cell(&drivers, 2, "next_salary").text, "$30,000,000");
    assert_eq!(cell(&drivers, 2, "next_until").value, Cell::Int(2029));
    assert!(cell(&drivers, 2, "next_team").target.is_some());
    assert!(
        cell(&drivers, 1, "next_team").target.is_none(),
        "no future deal, nothing to edit"
    );
    let engineers = career.view("engineers").unwrap();
    assert_eq!(engineers.rows.len(), 1);
    assert_eq!(cell(&engineers, 6, "stat25").value, Cell::Int(70));
    let facilities = career.view("facilities").unwrap();
    let level = &facilities.rows[0].cells[facilities.field("level").unwrap()];
    assert_eq!(level.text, "Level 1");
    assert_eq!(
        facilities
            .choices(0, facilities.field("level").unwrap())
            .unwrap()
            .len(),
        3
    );
    let calendar = career.view("calendar").unwrap();
    assert_eq!(calendar.rows.len(), 3);
    assert!(
        cell(&calendar, 1, "track").target.is_none(),
        "a finished race is locked"
    );
    assert_eq!(cell(&calendar, 3, "weekend").text, "Sprint");
    assert!(
        cell(&calendar, 3, "date").target.is_none(),
        "the order is fixed once the season started"
    );
    assert!(cell(&calendar, 3, "weather_r").target.is_some());
    assert_eq!(cell(&calendar, 3, "weather_r").text, "Cloudy");
    assert_eq!(calendar.rows[2].label, "Silverstone");
    let teams = career.view("teams").unwrap();
    assert_eq!(teams.rows.len(), 2);
    assert_eq!(cell(&teams, 2, "balance").text, "$2,898,454");
    assert_eq!(cell(&teams, 2, "engine").text, "Mercedes");
    assert!(
        cell(&teams, 1, "engine").target.is_none(),
        "a works team keeps its engine"
    );
    assert_eq!(cell(&teams, 1, "cap_spent").text, "$1,500,000");
    assert_eq!(cell(&teams, 1, "cap_left").text, "$137,700,000");
    let crew = career.view("pitcrew").unwrap();
    assert_eq!(crew.rows.len(), 2);
    assert_eq!(crew.fields[crew.field("stat32").unwrap()].label, "Jacks");
    assert_eq!(cell(&crew, 1, "stat32").text, "72.5");
    assert!(crew.fields[crew.field("stat32").unwrap()].proven);
    let results = career.view("results").unwrap();
    assert_eq!(results.rows[0].label, "Lando Norris");
    assert_eq!(results.fields[results.field("race1").unwrap()].label, "1 Bahrain");
    assert_eq!(cell(&results, 4, "race1").text, "DNF");
    assert_eq!(cell(&results, 2, "race1").text, "2");
    assert_eq!(cell(&results, 3, "team").text, "McLaren");
    assert_eq!(cell(&results, 3, "wins").text, "1");
    assert!(results.field("race2").is_none(), "a race not run has no column");
    let constructors = career.view("constructors").unwrap();
    assert_eq!(constructors.rows[0].label, "Ferrari");
    assert_eq!(cell(&constructors, 1, "podiums").text, "2");
    assert_eq!(cell(&constructors, 2, "dnfs").text, "1");
    let records = career.view("records").unwrap();
    assert_eq!(records.rows.len(), 2);
    assert_eq!(records.rows[0].label, "Lewis Hamilton");
    assert_eq!(cell(&records, 1, "wins").text, "103");
    assert_eq!(cell(&records, 1, "starts").text, "347");
    assert_eq!(cell(&records, 1, "best").text, "1");
    assert_eq!(cell(&records, 1, "first").text, "2007");
    assert!(
        records
            .rows
            .iter()
            .all(|r| r.cells.iter().all(|c| c.target.is_none()))
    );
}

#[test]
fn two_drivers_swap_seats_with_their_car_numbers_and_engineers() {
    let (_, path) = fixture("swap");
    let mut career = Career::open(&path).unwrap();
    career.swap_seats(1, 3).unwrap();
    let drivers = career.view("drivers").unwrap();
    assert_eq!(cell(&drivers, 1, "team").text, "McLaren");
    assert_eq!(cell(&drivers, 1, "seat").value, Cell::Int(1));
    assert_eq!(cell(&drivers, 3, "team").text, "Ferrari");
    assert_eq!(cell(&drivers, 3, "seat").value, Cell::Int(2));
    let db = career.db();
    assert_eq!(
        db.cell("Staff_DriverData", 1, "AssignedCarNumber").unwrap(),
        Cell::Int(1)
    );
    assert_eq!(
        db.cell("Staff_DriverData", 3, "AssignedCarNumber").unwrap(),
        Cell::Int(2)
    );
    let current: Vec<(i64, i64)> = db
        .conn
        .prepare("SELECT RaceEngineerID, DriverID FROM Staff_RaceEngineerDriverAssignments WHERE IsCurrentAssignment = 1")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(current, [(6, 1)]);
    assert!(
        career.changes()[0]
            .label
            .starts_with("Lewis Hamilton and Lando Norris swap seats")
    );
    let err = career.swap_seats(1, 6).unwrap_err().to_string();
    assert!(err.contains("different jobs"), "{err}");
    let made = career.changes().len();
    let err = career
        .set_field("drivers", 4, "team", "Ferrari")
        .unwrap_err()
        .to_string();
    assert!(err.contains("two drivers have seat 2"), "{err}");
    assert_eq!(career.changes().len(), made);
}

fn rows_of(career: &Career, table: &str, staff: i64) -> i64 {
    career
        .db()
        .conn
        .query_row(
            &format!("SELECT count(*) FROM {table} WHERE StaffID = ?1"),
            [staff],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_new_person_is_a_free_agent_who_takes_a_seat_and_can_go_again() {
    let (_, path) = fixture("people");
    let mut career = Career::open(&path).unwrap();
    let (scratch, _) = career.add_row("drivers", None).unwrap();
    let (copy, _) = career.add_row("drivers", Some(1)).unwrap();
    assert_eq!((scratch, copy), (7, 8));
    let drivers = career.view("drivers").unwrap();
    assert_eq!(cell(&drivers, 7, "first").text, "New");
    assert_eq!(cell(&drivers, 7, "last").text, "Driver");
    assert_eq!(cell(&drivers, 7, "stat2").value, Cell::Int(50));
    assert_eq!(cell(&drivers, 7, "team").value, Cell::Null);
    assert_eq!(cell(&drivers, 8, "last").text, "Hamilton");
    assert_eq!(cell(&drivers, 8, "stat3").value, Cell::Int(95));
    assert_eq!(cell(&drivers, 8, "mentality").value, Cell::Int(40));
    assert_eq!(cell(&drivers, 1, "number").value, Cell::Int(44));
    assert_eq!(cell(&drivers, 8, "number").value, Cell::Null);
    assert_eq!(
        career
            .db()
            .cell("Staff_DriverData", 8, "AssignedCarNumber")
            .unwrap(),
        Cell::Null
    );
    for table in ["Staff_GameData", "Staff_DriverData", "Staff_State"] {
        assert_eq!(rows_of(&career, table, 8), 1, "{table}");
    }
    assert_eq!(rows_of(&career, "Staff_PerformanceStats", 8), 2);
    assert!(drivers.row_ops.add && drivers.row_ops.remove && drivers.row_ops.proven);

    let err = career.add_row("drivers", Some(6)).unwrap_err().to_string();
    assert!(err.contains("no row 6"), "{err}");
    let (engineer, _) = career.add_row("engineers", None).unwrap();
    let engineers = career.view("engineers").unwrap();
    assert_eq!(cell(&engineers, engineer, "last").text, "Engineer");
    assert_eq!(cell(&engineers, engineer, "stat25").value, Cell::Int(50));

    career.swap_seats(8, 3).unwrap();
    let drivers = career.view("drivers").unwrap();
    assert_eq!(cell(&drivers, 8, "team").text, "McLaren");
    assert_eq!(cell(&drivers, 8, "seat").value, Cell::Int(1));
    assert_eq!(cell(&drivers, 3, "team").value, Cell::Null);
    assert_eq!(cell(&drivers, 8, "number").value, Cell::Int(7));
    assert_eq!(cell(&drivers, 3, "number").value, Cell::Int(4));
    let db = career.db();
    assert_eq!(
        db.cell("Staff_DriverData", 8, "AssignedCarNumber").unwrap(),
        Cell::Int(1)
    );
    assert_eq!(
        db.cell("Staff_DriverData", 3, "AssignedCarNumber").unwrap(),
        Cell::Null
    );
    let engineer_of = |driver: i64| -> i64 {
        db.conn
            .query_row(
                "SELECT count(*) FROM Staff_RaceEngineerDriverAssignments \
                 WHERE RaceEngineerID = 6 AND DriverID = ?1 AND IsCurrentAssignment = 1",
                [driver],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!((engineer_of(8), engineer_of(3)), (1, 0));
    let standing = |driver: i64| -> (i64, i64, i64) {
        db.conn
            .query_row(
                "SELECT Points, Position, RaceFormula FROM Races_DriverStandings WHERE SeasonID = 2025 AND DriverID = ?1",
                [driver],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    };
    assert_eq!((standing(8), standing(3)), ((0, 5, 1), (26, 1, 1)));
    assert!(career.changes().iter().any(|c| {
        c.label
            .starts_with("Lewis Hamilton takes the seat of Lando Norris")
    }));
    assert_eq!(
        career.changes().last().unwrap().label,
        "Lewis Hamilton: a line in the standings"
    );

    career
        .db()
        .conn
        .execute("UPDATE Staff_GameData SET Retired = 1 WHERE StaffID = 5", [])
        .unwrap();
    career.swap_seats(5, 1).unwrap();
    assert_eq!(
        cell(&career.view("drivers").unwrap(), 5, "number").value,
        Cell::Int(9)
    );
    assert_eq!(
        career
            .db()
            .cell("Staff_DriverData", 5, "HasSuperLicense")
            .unwrap(),
        Cell::Int(1)
    );
    assert_eq!(
        career.db().cell("Staff_GameData", 5, "Retired").unwrap(),
        Cell::Int(0)
    );
    let err = career.swap_seats(3, 1).unwrap_err().to_string();
    assert!(err.contains("neither"), "{err}");
    let made = career.changes().len();
    let err = career.remove_row("drivers", 8).unwrap_err().to_string();
    assert!(err.contains("has a contract"), "{err}");
    let err = career.remove_row("drivers", 1).unwrap_err().to_string();
    assert!(err.contains("Staff_RaceEngineerDriverAssignments"), "{err}");
    assert_eq!(career.changes().len(), made);
    career.remove_row("drivers", 7).unwrap();
    for table in [
        "Staff_BasicData",
        "Staff_GameData",
        "Staff_DriverData",
        "Staff_State",
        "Staff_PerformanceStats",
    ] {
        assert_eq!(rows_of(&career, table, 7), 0, "{table}");
    }
    assert!(career.view("drivers").unwrap().rows.iter().all(|r| r.id != 7));
}

#[test]
fn a_team_history_counts_what_came_before_the_career() {
    let (_, path) = fixture("history");
    let mut career = Career::open(&path).unwrap();
    let history = career.view("history").unwrap();
    assert_eq!(history.rows.len(), 2);
    assert_eq!(cell(&history, 1, "constructors").text, "16");
    assert_eq!(cell(&history, 1, "career_titles").text, "1");
    assert_eq!(cell(&history, 2, "career_wins").text, "0");
    assert!(history.fields.iter().all(|f| f.proven));
    career.set_field("history", 2, "constructors", "10").unwrap();
    assert_eq!(
        career
            .db()
            .cell(
                "Teams_RaceRecordBeforeGameStart",
                2,
                "TotalConstructorChampionshipWins"
            )
            .unwrap(),
        Cell::Int(10)
    );
}

#[test]
fn the_ai_works_down_one_list_of_steps() {
    let (_, path) = fixture("ai");
    let mut career = Career::open(&path).unwrap();
    let ai = career.view("ai").unwrap();
    assert!(ai.fields.iter().all(|f| f.proven));
    let texts = |id: i64| -> Vec<String> {
        [
            "task",
            "then",
            "role",
            "staff_goal",
            "building",
            "level",
            "refurbish",
            "part_goal",
            "speed",
        ]
        .iter()
        .map(|k| cell(&ai, id, k).text.clone())
        .collect()
    };
    assert_eq!(
        texts(1),
        ["Hire staff", "Moves on", "Driver", "50", "", "", "", "", ""]
    );
    assert_eq!(
        texts(2),
        [
            "Refurbish a building",
            "Moves on",
            "",
            "",
            "Design Centre",
            "5",
            "20.0%",
            "",
            ""
        ]
    );
    assert_eq!(texts(3)[..2], ["Wait for the steps above", "Waits until done"]);
    assert_eq!(texts(4)[7..], ["500", "Normal"]);
    assert!(cell(&ai, 1, "part_goal").target.is_none());
    career.set_field("ai", 4, "part_goal", "900").unwrap();
    career.set_field("ai", 1, "staff_goal", "70").unwrap();
    let db = career.db();
    assert_eq!(
        db.cell("Teams_PriorityList_Setting_DevelopCarPartData", 1, "AverageValue")
            .unwrap(),
        Cell::Int(900)
    );
    assert_eq!(
        db.cell("Teams_PriorityList_Setting_DevelopStaffData", 1, "MinAverage")
            .unwrap(),
        Cell::Int(70)
    );
}

#[test]
fn max_facilities_puts_every_building_of_the_players_team_at_its_top_level() {
    let (_, path) = fixture("max-facilities");
    let mut career = Career::open(&path).unwrap();
    career
        .db
        .conn
        .execute_batch(
            "UPDATE Buildings_HQ SET BuildingID = 10, DegradationValue = 0.3, BuildingState = 1, WorkDone = 40 \
             WHERE TeamID = 2 AND BuildingType = 1",
        )
        .unwrap();
    career.preset("max-facilities").unwrap();
    let hq = |team: i64| -> Vec<(i64, f64, i64, Option<i64>)> {
        career
            .db()
            .conn
            .prepare(
                "SELECT BuildingID, DegradationValue, BuildingState, WorkDone FROM Buildings_HQ WHERE TeamID = ?1 \
                 ORDER BY BuildingType",
            )
            .unwrap()
            .query_map([team], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    };
    assert_eq!(hq(2), [(12, 1.0, 2, None), (21, 1.0, 2, None)]);
    assert_eq!(hq(1), [(11, 0.5, 2, None), (20, 0.9, 2, None)]);
    assert!(
        career
            .changes()
            .iter()
            .any(|c| c.label == "Preset: Max facilities")
    );
    assert!(
        career
            .preset("chaos")
            .unwrap_err()
            .to_string()
            .contains("no preset chaos")
    );
    assert!(presets::PRESETS.iter().all(|p| p.proven));
}

#[test]
fn equal_cars_gives_every_f1_car_the_grids_average() {
    let (_, path) = fixture("equal-cars");
    let mut career = Career::open(&path).unwrap();
    career.preset("equal-cars").unwrap();
    let stat = |design: i64, stat: i64| -> (f64, f64) {
        career
            .db()
            .conn
            .query_row(
                "SELECT Value, UnitValue FROM Parts_Designs_StatValues WHERE DesignID = ?1 AND PartStat = ?2",
                [design, stat],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!((stat(1, 10), stat(3, 10)), ((625.0, 92.5), (625.0, 92.5)));
    assert_eq!((stat(6, 15), stat(8, 15)), ((350.0, 57.0), (350.0, 57.0)));
    let (wing, unit) = stat(4, 7);
    assert!((wing - 523.1).abs() < 1e-9 && (unit - 4.0462).abs() < 1e-9);
    assert_eq!(stat(5, 7), (597.8, 4.2));
    assert_eq!(stat(10, 10), (1000.0, 100.0));
}

#[test]
fn underdog_gives_the_slowest_chassis_the_grids_best_parts() {
    let (_, path) = fixture("underdog");
    let mut career = Career::open(&path).unwrap();
    career.preset("underdog").unwrap();
    let stat = |design: i64, stat: i64| -> (f64, f64) {
        career
            .db()
            .conn
            .query_row(
                "SELECT Value, UnitValue FROM Parts_Designs_StatValues WHERE DesignID = ?1 AND PartStat = ?2",
                [design, stat],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    let (wing, unit) = stat(2, 7);
    assert!(
        (wing - 548.0).abs() < 1e-6 && (unit - 4.096).abs() < 1e-9,
        "{wing} {unit}"
    );
    assert_eq!(stat(4, 7), (548.0, 4.1));
    assert_eq!(stat(1, 10), (500.0, 90.0));
    assert!(
        career
            .changes()
            .iter()
            .all(|c| c.label == "Preset: Underdog" || c.label.starts_with("Preset: Underdog ("))
    );
}

#[test]
fn a_grid_goes_out_as_json_and_puts_everyone_back_in_their_seat() {
    let (_, path) = fixture("grid");
    let mut career = Career::open(&path).unwrap();
    career
        .db
        .conn
        .execute_batch(
            "INSERT INTO Staff_Contracts VALUES (5, 0, 3, 1, 2026, 100000), (5, 0, 1, 3, 2026, 100000)",
        )
        .unwrap();
    let grid = career.grid().unwrap();
    assert_eq!(grid.seats.iter().filter(|s| s.staff == 5).count(), 2);
    let json = grid.to_json().unwrap();
    assert_eq!(grid::Grid::from_json(&json).unwrap(), grid);
    let lewis = grid.seats.iter().find(|s| s.staff == 1).unwrap();
    assert_eq!((lewis.team, lewis.pos, lewis.job), (1, 2, 0));
    assert_eq!(
        (lewis.name.as_str(), lewis.team_name.as_str()),
        ("Lewis Hamilton", "Ferrari")
    );
    assert_eq!(lewis.number, Some(44));
    assert_eq!(lewis.terms["Salary"], 50_000_000.0);
    assert!(grid.seats.iter().all(|s| s.staff != 2 || s.team == 1));

    career.swap_seats(1, 3).unwrap();
    career.set_field("drivers", 1, "number", "7").unwrap();
    let seat = |career: &Career, staff: i64| -> (i64, i64, i64) {
        career
            .db()
            .conn
            .query_row(
                "SELECT TeamID, PosInTeam, Salary FROM Staff_Contracts WHERE StaffID = ?1 AND ContractType = 0",
                [staff],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    };
    assert_eq!(seat(&career, 1).0, 2);

    let mut moved = grid.clone();
    moved.seats.push(grid::Seat {
        staff: 99,
        name: "Nobody Here".into(),
        pos: 9,
        ..lewis.clone()
    });
    moved.seats.push(grid::Seat {
        staff: 98,
        name: "Someone Else".into(),
        team: 7,
        team_key: "[TeamName_F1_Brawn]".into(),
        team_name: "Brawn".into(),
        ..lewis.clone()
    });
    let (notes, made) = career.import_grid(&moved).unwrap();
    assert!(!made.is_empty());
    assert_eq!(
        notes,
        [
            "Nobody Here isn't in this career, so is left out",
            "this career has no Brawn, so Someone Else is left out"
        ]
    );
    assert_eq!(seat(&career, 1), (1, 2, 50_000_000));
    assert_eq!(seat(&career, 3), (2, 1, 20_000_000));
    let numbers: Vec<(i64, i64)> = career
        .db()
        .conn
        .prepare("SELECT Number, CurrentHolder FROM Staff_DriverNumbers WHERE CurrentHolder IS NOT NULL ORDER BY Number")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(numbers, [(4, 3), (16, 2), (44, 1), (81, 4)]);
    assert_eq!(career.grid().unwrap(), grid);

    let edits = career.edits();
    let (notes, made) = career.import_grid(&grid).unwrap();
    assert!(notes.is_empty() && made.is_empty());
    assert_eq!(career.edits(), edits);

    let mut reserve = grid.clone();
    for s in reserve.seats.iter_mut().filter(|s| s.team == 1) {
        match (s.staff, s.pos) {
            (2, _) => s.pos = 3,
            (5, _) => s.pos = 1,
            _ => {}
        }
    }
    let (notes, made) = career.import_grid(&reserve).unwrap();
    assert!(made.is_empty());
    assert_eq!(
        notes,
        [
            "Free Agent has seats in two series, so Charles Leclerc doesn't move to Ferrari seat 3",
            "Free Agent has seats in two series, so Free Agent doesn't move to Ferrari seat 1"
        ]
    );

    let mut twice = grid.clone();
    twice.seats.push(grid.seats[0].clone());
    assert!(
        career
            .import_grid(&twice)
            .unwrap_err()
            .to_string()
            .contains("in the grid twice")
    );
    let other = grid::Grid {
        game: "f1_25".into(),
        seats: Vec::new(),
    };
    assert!(
        career
            .import_grid(&other)
            .unwrap_err()
            .to_string()
            .contains("not F1 Manager 2024")
    );
}

#[test]
fn compare_names_every_cell_and_row_two_careers_hold_differently() {
    let (data, path) = fixture("compare");
    let (_, other) = fixture("compare-other");
    let mut career = Career::open(&path).unwrap();
    assert_eq!(career.compare(&other, 100).unwrap(), vec![]);
    let before = career
        .db()
        .cell(
            "Teams_RaceRecordBeforeGameStart",
            1,
            "TotalConstructorChampionshipWins",
        )
        .unwrap();
    career.set_rows("history", &[1], "constructors", "10").unwrap();
    let (added, _) = career.add_row("drivers", None).unwrap();
    let diffs = career.compare(&other, 1000).unwrap();
    assert!(
        diffs.contains(&compare::Diff {
            table: "Teams_RaceRecordBeforeGameStart".into(),
            rowid: 1,
            what: compare::Differs::Cell {
                column: "TotalConstructorChampionshipWins".into(),
                a: Cell::Int(10),
                b: before,
            },
        }),
        "{diffs:?}"
    );
    let only = |diffs: &[compare::Diff], what: compare::Differs| {
        diffs
            .iter()
            .any(|d| d.table == "Staff_BasicData" && d.rowid == added && d.what == what)
    };
    assert!(only(&diffs, compare::Differs::OnlyA));
    assert_eq!(career.compare(&other, 1).unwrap().len(), 1);

    std::fs::create_dir_all(&data).unwrap();
    let db = data.join("edited.db");
    career.export(&db).unwrap();
    let back = Career::open(&other).unwrap().compare(&db, 1000).unwrap();
    assert_eq!(back.len(), diffs.len());
    assert!(only(&back, compare::Differs::OnlyB));
}

#[test]
fn undo_takes_back_the_last_write_and_only_that() {
    let (_, path) = fixture("undo");
    let mut career = Career::open(&path).unwrap();
    assert_eq!(career.undoable(), None);
    assert_eq!(career.undo().unwrap(), None);
    let titles = |career: &Career| {
        career
            .db()
            .cell(
                "Teams_RaceRecordBeforeGameStart",
                1,
                "TotalConstructorChampionshipWins",
            )
            .unwrap()
    };
    let people = |career: &Career| {
        career
            .db()
            .conn
            .query_row("SELECT count(*) FROM Staff_BasicData", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let (start, staff) = (titles(&career), people(&career));
    career.set_rows("history", &[1], "constructors", "10").unwrap();
    let after_one = career.changes().to_vec();
    let (_, added) = career.add_row("drivers", None).unwrap();
    assert_eq!((people(&career), career.edits()), (staff + 1, 2));
    let revision = career.revision();

    let undone = career.undo().unwrap().unwrap();
    assert_eq!(undone, added[0].label);
    assert_eq!(people(&career), staff);
    assert_eq!(titles(&career), Cell::Int(10));
    assert_eq!((career.changes(), career.edits()), (after_one.as_slice(), 1));
    assert!(career.revision() > revision);
    assert!(career.dirty());

    assert_eq!(career.undoable(), Some(after_one[0].label.as_str()));
    career.undo().unwrap();
    assert_eq!(
        (titles(&career), career.edits(), career.dirty()),
        (start.clone(), 0, false)
    );
    assert_eq!(career.undo().unwrap(), None);

    career.set_rows("history", &[1], "constructors", "11").unwrap();
    career.discard().unwrap();
    assert_eq!((career.undoable(), titles(&career)), (None, start));
}

#[test]
fn a_bulk_edit_sets_one_field_on_many_rows_as_one_change_or_not_at_all() {
    let (_, path) = fixture("bulk");
    let mut career = Career::open(&path).unwrap();
    let titles = |career: &Career, team: i64| {
        career
            .db()
            .cell(
                "Teams_RaceRecordBeforeGameStart",
                team,
                "TotalConstructorChampionshipWins",
            )
            .unwrap()
    };
    let made = career.set_rows("history", &[1, 2], "constructors", "10").unwrap();
    assert_eq!(made.len(), 2);
    assert_eq!(career.edits(), 1);
    assert_eq!(
        (titles(&career, 1), titles(&career, 2)),
        (Cell::Int(10), Cell::Int(10))
    );

    let again = career
        .set_rows("history", &[1, 2], "constructors", " 10 ")
        .unwrap();
    assert!(again.is_empty());
    assert_eq!(career.edits(), 1);

    let err = career
        .set_rows("history", &[1, 9], "constructors", "3")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no row 9"), "{err}");
    assert_eq!(titles(&career, 1), Cell::Int(10));

    let number = |career: &Career, driver: i64| {
        career
            .db()
            .conn
            .query_row(
                "SELECT Number FROM Staff_DriverNumbers WHERE CurrentHolder = ?1",
                [driver],
                |r| r.get::<_, i64>(0),
            )
            .ok()
    };
    let before = (number(&career, 1), number(&career, 3));
    let err = career
        .set_rows("drivers", &[1, 3], "number", "7")
        .unwrap_err()
        .to_string();
    assert!(err.contains("number 7 is"), "{err}");
    assert_eq!((number(&career, 1), number(&career, 3)), before);
    assert_eq!(career.edits(), 1);
    assert_eq!(career.revision(), 1);
    career.discard().unwrap();
    assert_eq!(career.revision(), 2);
}

#[test]
fn a_row_matches_a_search_with_every_word_in_its_label_or_cells() {
    let row = |label: &str, cells: &[&str]| RowView {
        id: 1,
        label: label.into(),
        cells: cells
            .iter()
            .map(|t| CellView {
                value: Cell::Text((*t).into()),
                text: (*t).into(),
                target: None,
                choices: None,
            })
            .collect(),
    };
    let lewis = row("Lewis Hamilton", &["HAM", "Ferrari", "United Kingdom"]);
    assert!(lewis.matches(&names::terms("")));
    assert!(lewis.matches(&names::terms("ham ferrari")));
    assert!(lewis.matches(&names::terms("United")));
    assert!(!lewis.matches(&names::terms("ham mclaren")));
    let checo = row("Sergio Pérez", &["PER", "Red Bull Racing"]);
    assert!(checo.matches(&names::terms("perez")));
    assert!(checo.matches(&names::terms("PÉREZ red")));
    assert!(row("Timo Groß", &[]).matches(&names::terms("gross")));
}

#[test]
fn a_search_finds_rows_in_every_section_and_tables_by_name() {
    let (_, path) = fixture("search");
    let career = Career::open(&path).unwrap();
    let hits = career.search("  LECLERC ", 50).unwrap();
    assert_eq!(hits[0].section, "drivers");
    assert_eq!(
        (hits[0].row, hits[0].label.as_str()),
        (Some(2), "Charles Leclerc")
    );
    let ferrari = career.search("ferrari", 100).unwrap();
    assert!(ferrari.iter().any(|h| h.section == "teams" && h.row == Some(1)));
    assert!(ferrari.iter().any(|h| h.section == "history" && h.row == Some(1)));
    assert!(
        ferrari
            .iter()
            .any(|h| h.section == "drivers" && h.label == "Lewis Hamilton")
    );
    let tables = career.search("priority list", 50).unwrap();
    assert!(
        tables
            .iter()
            .any(|h| h.row.is_none() && h.section == "Teams_PriorityList")
    );
    assert_eq!(career.search("ferrari", 2).unwrap().len(), 2);
    assert!(career.search("   ", 50).unwrap().is_empty());
}

#[test]
fn a_pit_crew_stat_moves_its_month_start_with_it() {
    let (_, path) = fixture("pit-crew");
    let mut career = Career::open(&path).unwrap();
    career.set_field("pitcrew", 1, "stat32", "90").unwrap();
    let stat: (f64, f64) = career
        .db()
        .conn
        .query_row(
            "SELECT Val, MonthStartVal FROM Staff_PitCrew_PerformanceStats WHERE TeamID = 1 AND StatID = 32",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(stat, (90.0, 90.0));
}

#[test]
fn a_driver_takes_a_free_race_number_and_the_champion_keeps_the_1() {
    let (_, path) = fixture("race-numbers");
    let mut career = Career::open(&path).unwrap();
    let number = |c: &Career, id: i64| cell(&c.view("drivers").unwrap(), id, "number").value.clone();
    let holders = |c: &Career| -> Vec<(i64, i64)> {
        c.db()
            .conn
            .prepare("SELECT Number, CurrentHolder FROM Staff_DriverNumbers WHERE CurrentHolder IS NOT NULL ORDER BY Number")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let drivers = career.view("drivers").unwrap();
    let f = drivers.field("number").unwrap();
    assert!(drivers.fields[f].editable && drivers.fields[f].proven);

    career.set_field("drivers", 1, "number", "#7").unwrap();
    assert_eq!(number(&career, 1), Cell::Int(7));
    assert_eq!(holders(&career), vec![(4, 3), (7, 1), (16, 2), (81, 4)]);
    let err = career
        .set_field("drivers", 1, "number", "16")
        .unwrap_err()
        .to_string();
    assert!(err.contains("number 16 is Charles Leclerc's"), "{err}");
    for bad in ["0", "100", "seven"] {
        let err = career
            .set_field("drivers", 1, "number", bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("1 to 99"), "{err}");
    }
    let err = career
        .set_field("drivers", 1, "number", "50")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no race number 50"), "{err}");
    let err = career
        .set_field("drivers", 5, "number", "9")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no F1 seat"), "{err}");

    career.set_field("drivers", 1, "number", "1").unwrap();
    assert_eq!(number(&career, 1), Cell::Int(1));
    career.set_field("drivers", 1, "number", "9").unwrap();
    assert_eq!(number(&career, 1), Cell::Int(9));
    assert_eq!(holders(&career), vec![(1, 1), (4, 3), (9, 1), (16, 2), (81, 4)]);
    let made = career.changes().len();
    career.set_field("drivers", 1, "number", "9").unwrap();
    assert_eq!(career.changes().len(), made);
    assert!(
        career
            .changes()
            .last()
            .unwrap()
            .label
            .starts_with("Lewis Hamilton: Number")
    );
}

#[test]
fn the_car_compares_every_part_stat_across_the_teams() {
    let (_, path) = fixture("car-stats");
    let career = Career::open(&path).unwrap();
    let stats = career.car_stats().unwrap();
    let power = stats
        .iter()
        .find(|s| s.part == "Engine" && s.stat == "Power")
        .unwrap();
    assert_eq!(power.teams, [(1, 50.0), (2, 75.0)]);
    assert!(stats.iter().all(|s| !s.stat.starts_with("DEPRECATED")));
    assert!(
        stats
            .iter()
            .any(|s| s.part == "Front Wing" && s.stat == "Low Speed Downforce")
    );
}

#[test]
fn a_new_engine_supplier_puts_its_engine_ers_and_gearbox_on_the_car() {
    let (_, path) = fixture("engine");
    let mut career = Career::open(&path).unwrap();
    let made = career.set_field("teams", 2, "engine", "Ferrari").unwrap();
    assert_eq!(made.len(), 1 + 2 + 2 + 2 + 1);
    let db = career.db();
    let stat = |design: i64, stat: i64| -> (f64, f64) {
        db.conn
            .query_row(
                "SELECT UnitValue, Value FROM Parts_Designs_StatValues WHERE DesignID = ?1 AND PartStat = ?2",
                [design, stat],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(stat(3, 10), (90.0, 500.0));
    assert_eq!(stat(8, 15), (60.0, 600.0));
    assert_eq!(stat(9, 15), (55.0, 400.0));
    assert_eq!(
        stat(1, 10),
        (90.0, 500.0),
        "the supplier's own design is left alone"
    );
    let paying: i64 = db
        .conn
        .query_row(
            "SELECT EngineManufacturerID FROM Parts_EnginePurchase_MonthlyPayments WHERE TeamID = 2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(paying, 1);
    let err = career
        .set_raw("Parts_TeamHistory", 1, "EngineManufacturer", "2")
        .unwrap_err()
        .to_string();
    assert!(err.contains("Ferrari builds its own engines"), "{err}");
    let past = career
        .set_raw("Parts_TeamHistory", 3, "EngineManufacturer", "1")
        .unwrap();
    assert_eq!(past.len(), 1, "a past season's supplier doesn't touch the car");
}

#[test]
fn teams_come_with_their_series_and_the_players_team() {
    let (_, path) = fixture("teams");
    let career = Career::open(&path).unwrap();
    let teams = career.teams().unwrap();
    let names: Vec<(&str, i64, bool)> = teams
        .iter()
        .map(|t| (t.name.as_str(), t.formula, t.player))
        .collect();
    assert_eq!(
        names,
        [("Ferrari", 1, false), ("McLaren", 1, true), ("Prema", 2, false)]
    );
    assert!(teams.iter().all(|t| t.colour.is_none()));
}

#[test]
fn a_future_deal_changes_like_the_current_one() {
    let (_data, path) = fixture("future-deal");
    let mut career = Career::open(&path).unwrap();
    career.set_field("drivers", 2, "next_salary", "32000000").unwrap();
    career.set_field("drivers", 2, "next_team", "Ferrari").unwrap();
    let drivers = career.view("drivers").unwrap();
    assert_eq!(cell(&drivers, 2, "next_salary").value, Cell::Int(32_000_000));
    assert_eq!(cell(&drivers, 2, "next_team").text, "Ferrari");
    assert_eq!(cell(&drivers, 2, "team").text, "Ferrari");
    assert_eq!(cell(&drivers, 2, "salary").text, "$19,500,000");
}

#[test]
fn rows_go_on_and_off_a_list_under_a_row() {
    let (_data, path) = fixture("rows");
    let mut career = Career::open(&path).unwrap();
    career
        .db
        .conn
        .execute_batch(
            "CREATE TABLE Teams_Colours (ColourID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, TeamID INTEGER NOT NULL, \
             Colour INTEGER NOT NULL, FOREIGN KEY (TeamID) REFERENCES Teams (TeamID) ON DELETE CASCADE); \
             INSERT INTO Teams_Colours (TeamID, Colour) VALUES (2, 4294901760), (2, 4278255360), (1, 4278190335);",
        )
        .unwrap();
    let refused = |r: Result<Vec<Change>>| r.unwrap_err().to_string();
    let teams = career.view("teams").unwrap();
    assert_eq!(
        teams.children,
        [ChildView {
            key: "colours".into(),
            title: "Colours".into()
        }]
    );
    assert!(teams.fields.iter().all(|f| f.proven || f.key == "name"));
    let name = &teams.fields[teams.field("name").unwrap()];
    assert!(name.editable && !name.proven);
    assert_eq!(teams.row_ops, RowOps::default());
    let colours = career.view("teams/colours/2").unwrap();
    assert_eq!(
        (colours.id.as_str(), colours.title.as_str()),
        ("teams/colours/2", "Colours")
    );
    let labels: Vec<&str> = colours.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["McLaren colour 1", "McLaren colour 2"]);
    assert_eq!(
        colours.row_ops,
        RowOps {
            add: true,
            remove: true,
            proven: false
        }
    );
    assert!(colours.fields[0].editable && !colours.fields[0].proven);

    let (fresh, made) = career.add_row("teams/colours/2", None).unwrap();
    assert_eq!((made.len(), made[0].did), (1, Did::Insert));
    assert_eq!(made[0].label, "Colours: new row");
    assert!(made[0].row.contains(&("TeamID".to_owned(), Cell::Int(2))));
    assert!(
        made[0]
            .row
            .contains(&("Colour".to_owned(), Cell::Int(4_278_190_080)))
    );
    let (copy, made) = career.add_row("teams/colours/2", Some(1)).unwrap();
    assert_eq!(made[0].label, "Colours: copy of McLaren colour 1");
    assert!(![1, 2, 3, fresh].contains(&copy));
    assert_eq!(
        career.db().cell("Teams_Colours", copy, "Colour").unwrap(),
        Cell::Int(4_294_901_760)
    );
    assert_eq!(career.view("teams/colours/2").unwrap().rows.len(), 4);
    career
        .set_field("teams/colours/2", copy, "colour", "#0000ff")
        .unwrap();
    assert_eq!(
        career.db().cell("Teams_Colours", copy, "Colour").unwrap(),
        Cell::Int(4_278_190_335)
    );
    let colours = career.view("teams/colours/2").unwrap();
    assert_eq!(cell(&colours, copy, "colour").text, "#0000FF");
    assert!(refused(career.set_field("teams/colours/2", copy, "colour", "blue")).contains("#RRGGBB"));

    let made = career.remove_row("teams/colours/2", 1).unwrap();
    assert_eq!(
        (made[0].did, made[0].label.as_str()),
        (Did::Delete, "Colours: McLaren colour 1 removed")
    );
    assert!(
        made[0]
            .row
            .contains(&("Colour".to_owned(), Cell::Int(4_294_901_760)))
    );
    assert!(refused(career.remove_row("teams/colours/2", 3)).contains("no row 3"));
    assert!(refused(career.remove_row("teams", 1)).contains("can't be removed"));
    assert!(refused(career.remove_row("teams/sponsors/2", 1)).contains("no list sponsors"));
    assert!(
        career
            .view("teams/colours")
            .unwrap_err()
            .to_string()
            .contains("section/list/row")
    );
    assert_eq!(career.changes().len(), 4);
}

fn calendar(career: &Career) -> Vec<(i64, i64, i64)> {
    career
        .db
        .conn
        .prepare("SELECT RaceID, TrackID, Day FROM Races WHERE SeasonID = 2025 ORDER BY RaceID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

#[test]
fn races_go_on_and_off_the_calendar_before_the_first_race() {
    let (root, path) = fixture("calendar");
    let mut career = Career::open(&path).unwrap();
    let refused = |r: Result<Vec<Change>>| r.unwrap_err().to_string();
    assert!(career.calendar_locked().unwrap().unwrap().contains("has started"));
    assert!(refused(career.add_race(6, None)).contains("has started"));
    career
        .db
        .conn
        .execute_batch("UPDATE Races SET State = 0 WHERE RaceID = 1")
        .unwrap();
    assert!(
        career
            .calendar_locked()
            .unwrap()
            .unwrap()
            .contains("Races_Results already has rows")
    );
    career.db.conn.execute_batch("DELETE FROM Races_Results").unwrap();
    assert_eq!(career.calendar_locked().unwrap(), None);
    assert_eq!(
        career.addable_tracks().unwrap(),
        vec![(11, "Jeddah".to_owned()), (6, "Monaco".to_owned())]
    );

    let made = career.add_race(6, None).unwrap();
    assert_eq!(made[0].label, "Calendar: Monaco added on 2025-05-25");
    let made = career.add_race(11, None).unwrap();
    assert_eq!(made[0].label, "Calendar: Jeddah added on 2025-03-29");
    assert_eq!(
        calendar(&career),
        vec![
            (5, 2, 45725),
            (6, 1, 45739),
            (7, 11, 45745),
            (8, 10, 45753),
            (9, 6, 45802)
        ]
    );
    assert_eq!(
        career.db().cell("Races", 7, "WeatherStateRace").unwrap(),
        Cell::Int(1)
    );
    assert_eq!(
        career.db().cell("Races", 7, "TemperatureRace").unwrap(),
        Cell::Real(27.5)
    );
    assert_eq!(
        career.db().cell("Races", 9, "WeatherStatePractice").unwrap(),
        Cell::Int(2)
    );
    assert!(refused(career.add_race(6, None)).contains("already on the 2025 calendar"));
    assert!(refused(career.add_race(8, None)).contains("no race weekend for Paul Ricard"));
    assert!(refused(career.add_race(99, None)).contains("no track 99"));
    assert!(refused(career.remove_race(4)).contains("only the 2025 calendar changes"));
    career
        .db
        .conn
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 19) \
             INSERT INTO Races SELECT 100 + i, 2025, 45900 + 7 * i, 2, 0, 0, 20, 1, 0, 20, 1, 0, 20, 1, 0 FROM n",
        )
        .unwrap();
    assert!(refused(career.add_race(8, None)).contains("24 races, the most the game runs"));
    career
        .db
        .conn
        .execute_batch("DELETE FROM Races WHERE RaceID > 100")
        .unwrap();

    let made = career.remove_race(6).unwrap();
    assert_eq!(made[0].label, "Calendar: Albert Park taken off");
    assert_eq!(made[0].did, Did::Delete);
    assert!(made[0].row.contains(&("TrackID".to_owned(), Cell::Int(1))));
    assert_eq!(
        calendar(&career),
        vec![(5, 2, 45725), (6, 11, 45745), (7, 10, 45753), (8, 6, 45802)]
    );
    assert!(refused(career.add_race(1, Some(45750))).contains("less than 6 days"));
    assert!(refused(career.add_race(1, Some(45730))).contains("gone by"));
    career.add_race(1, Some(45760)).unwrap();
    career.set_field("calendar", 9, "date", "2025-03-23").unwrap();
    assert_eq!(
        calendar(&career),
        vec![
            (5, 2, 45725),
            (6, 6, 45739),
            (7, 11, 45745),
            (8, 10, 45753),
            (9, 1, 45760)
        ]
    );
    assert!(refused(career.set_field("calendar", 7, "date", "2025-04-07")).contains("days apart"));
    assert_eq!(career.changes().len(), 5);
    let rows = |r: Result<(i64, Vec<Change>)>| r.map(|(_, made)| made);
    assert!(refused(rows(career.add_row("calendar", None))).contains("every track"));
    assert!(refused(rows(career.add_row("calendar", Some(5)))).contains("can't be copied"));
    let made = career.remove_row("calendar", 9).unwrap();
    assert_eq!(made[0].label, "Calendar: Albert Park taken off");
    let (race, made) = career.add_row("calendar", None).unwrap();
    assert_eq!(made[0].did, Did::Insert);
    assert_eq!(career.db().cell("Races", race, "TrackID").unwrap(), Cell::Int(1));
    assert_eq!(career.changes().len(), 7);

    career.save(&root).unwrap();
    let again = Career::open(&path).unwrap();
    assert_eq!(calendar(&again), calendar(&career));
    let seq: i64 = again
        .db
        .conn
        .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'Races'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(seq, 9);
    std::fs::remove_dir_all(path.parent().unwrap()).ok();
}

#[test]
fn edits_save_back_with_a_backup_and_a_fresh_description() {
    let (root, path) = fixture("edit");
    let before = std::fs::read(&path).unwrap();
    let mut career = Career::open(&path).unwrap();
    career.set_field("drivers", 1, "first", "Kimi").unwrap();
    career.set_field("drivers", 1, "stat2", "99").unwrap();
    career.set_field("drivers", 1, "country", "Monaco").unwrap();
    career.set_field("teams", 2, "balance", "$150,000,000").unwrap();
    career.set_field("career", 1, "first", "Alex").unwrap();
    career
        .set_field("calendar", 3, "weather_r", "Heavy rain")
        .unwrap();
    career
        .set_field("facilities", 2, "level", "Level 2")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(career.changes().len(), 8);
    assert_eq!(career.changes()[0].label, "Lewis Hamilton: First name");
    let backup = career.save(&root).unwrap().unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), before);
    assert!(!career.dirty());

    let again = Career::open(&path).unwrap();
    let drivers = again.view("drivers").unwrap();
    assert_eq!(
        cell(&drivers, 1, "first").value,
        Cell::Text("[STRING_LITERAL:Value=|Kimi|]".into())
    );
    assert_eq!(cell(&drivers, 1, "first").text, "Kimi");
    assert_eq!(cell(&drivers, 1, "stat2").value, Cell::Int(99));
    assert_eq!(cell(&drivers, 1, "country").text, "Monaco");
    assert_eq!(
        cell(&again.view("teams").unwrap(), 2, "balance").value,
        Cell::Int(150_000_000)
    );
    assert_eq!(
        cell(&again.view("calendar").unwrap(), 3, "weather_r").value,
        Cell::Int(32)
    );
    assert_eq!(again.db().cell("Races", 3, "RainRace").unwrap(), Cell::Int(1));
    let meta = again.meta().unwrap();
    assert_eq!(meta.first_name, "Alex");
    assert_eq!(
        (meta.current_race, meta.track_id, meta.races_in_season),
        (2, 1, 3)
    );
    let save = saves::read(&path).unwrap();
    assert_eq!(save.older, [b"older".to_vec(), b"oldest".to_vec()]);
    assert_eq!(
        meta.checksum,
        crate::game_folder::baseline::hex(&md5_of(&save.db))
    );
}

#[test]
fn a_session_of_saves_keeps_one_backup_and_can_go_back_to_it() {
    let (root, path) = fixture("session");
    let before = std::fs::read(&path).unwrap();
    let mut career = Career::open(&path).unwrap();
    let mut session = None;
    career.set_field("drivers", 1, "first", "Kimi").unwrap();
    let first = career.save_in(&root, &mut session).unwrap();
    assert!(first.is_some());
    assert_eq!(session, first);
    career.set_field("drivers", 1, "first", "Alex").unwrap();
    assert_eq!(career.save_in(&root, &mut session).unwrap(), None);
    career.set_field("drivers", 1, "stat2", "99").unwrap();
    assert_eq!(career.save_in(&root, &mut session).unwrap(), None);
    assert_eq!(saves::backups(&root).len(), 1, "one backup for the whole session");
    assert_eq!(std::fs::read(session.as_ref().unwrap()).unwrap(), before);
    assert_ne!(std::fs::read(&path).unwrap(), before);
    saves::restore(session.as_ref().unwrap(), &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_dir_all(path.parent().unwrap()).ok();
}

fn md5_of(bytes: &[u8]) -> [u8; 16] {
    use md5::{Digest, Md5};
    Md5::digest(bytes).into()
}

#[test]
fn describing_a_save_the_game_wrote_without_a_day_gives_it_the_database_day() {
    let db = fixture_db();
    let mut save = Save::parse(&career_file([&db, b"older", b"oldest"])).unwrap();
    for name in ["MetaData", "m_metadataBackup"] {
        if let Some(Value::Struct(props)) = save.gvas.get_mut(name, 0).map(|p| &mut p.value) {
            props.retain(|p| p.name != "Day");
        }
    }
    assert_eq!(save.meta().unwrap().day, 0);
    let career = Db::open(&db).unwrap();
    career
        .conn
        .execute_batch("UPDATE Player_State SET Day = 46069")
        .unwrap();
    describe(&career, &mut save).unwrap();
    save.mirror_meta();
    let back = Save::parse(&save.to_bytes()).unwrap();
    assert_eq!(back.meta().unwrap().day, 46069);
    let older = back.gvas.get("m_metadataBackup", 0).unwrap();
    assert_eq!(older.field("Day"), Some(&Value::Int64(46069)));
}

#[test]
fn a_description_keeps_a_race_weekend_only_while_the_career_may_have_one_open() {
    let table = "CREATE TABLE Save_Weekend (RaceID INTEGER, WeekendStage INTEGER);";
    let open = format!("{table} INSERT INTO Save_Weekend VALUES (3, 9);");
    for (sql, kept) in [(table, false), (open.as_str(), true), ("", true)] {
        let db = fixture_db();
        let mut save = Save::parse(&career_file([&db, b"older", b"oldest"])).unwrap();
        for name in ["MetaData", "m_metadataBackup"] {
            let Some(Value::Struct(props)) = save.gvas.get_mut(name, 0).map(|p| &mut p.value) else {
                panic!("no {name}");
            };
            let mut stage = props.iter().find(|p| p.name == "TeamID").unwrap().clone();
            for field in ["RaceWeekendInProgress", "SessionInProgress", "WeekendStage"] {
                stage.name = field.into();
                props.push(stage.clone());
            }
        }
        let career = Db::open(&db).unwrap();
        career.conn.execute_batch(sql).unwrap();
        describe(&career, &mut save).unwrap();
        let back = Save::parse(&save.to_bytes()).unwrap();
        for field in ["RaceWeekendInProgress", "SessionInProgress", "WeekendStage"] {
            let has = |name| back.gvas.get(name, 0).unwrap().field(field).is_some();
            assert_eq!(has("MetaData"), kept, "{field} after `{sql}`");
            assert!(has("m_metadataBackup"), "{field} of the older copy");
        }
        assert_eq!(back.meta().unwrap().team_id, save.meta().unwrap().team_id);
    }
}

#[test]
fn bad_edits_are_refused_and_change_nothing() {
    let (root, path) = fixture("refuse");
    let mut career = Career::open(&path).unwrap();
    let refused = |c: &mut Career, s: &str, row: i64, f: &str, v: &str| {
        c.set_field(s, row, f, v).unwrap_err().to_string()
    };
    assert!(refused(&mut career, "drivers", 1, "stat2", "101").contains("0 to 100"));
    assert!(refused(&mut career, "drivers", 1, "first", "a|b").contains("name"));
    assert!(refused(&mut career, "drivers", 1, "first", "").contains("empty"));
    assert!(refused(&mut career, "drivers", 1, "team", "Williams").contains("not one of"));
    assert!(refused(&mut career, "drivers", 1, "age", "30").contains("can't be changed"));
    assert!(refused(&mut career, "regulations", 3, "value", "9").contains("2 to 6"));
    assert!(refused(&mut career, "calendar", 2, "date", "2025-04-20").contains("can't be changed"));
    assert!(refused(&mut career, "calendar", 2, "weather_r", "Snow").contains("not one of"));
    let raw = |c: &mut Career, t: &str, row: i64, col: &str, v: &str| {
        c.set_raw(t, row, col, v).unwrap_err().to_string()
    };
    assert!(raw(&mut career, "Races", 2, "Day", "2024-03-01").contains("not in 2025"));
    assert!(raw(&mut career, "Races", 2, "Day", "2025-04-06").contains("two races"));
    assert!(raw(&mut career, "Races", 2, "TrackID", "10").contains("twice"));
    assert!(raw(&mut career, "Races", 2, "WeatherStateRace", "3").contains("weather state"));
    assert!(refused(&mut career, "drivers", 1, "seat", "1").contains("two drivers have seat 1"));
    let err = career
        .set_raw("Staff_BasicData", 1, "CountryID", "77")
        .unwrap_err()
        .to_string();
    assert!(err.contains("point at a row Countries doesn't have"), "{err}");
    let err = career
        .set_raw("Staff_BasicData", 1, "StaffID", "77")
        .unwrap_err()
        .to_string();
    assert!(err.contains("key"), "{err}");
    let err = career.set_raw("Nope", 1, "X", "1").unwrap_err().to_string();
    assert!(err.contains("no table Nope"), "{err}");
    assert!(career.changes().is_empty());
    assert!(!career.dirty());
    assert_eq!(career.save(&root).unwrap(), None);
    assert_eq!(
        cell(&career.view("drivers").unwrap(), 1, "stat2").value,
        Cell::Int(93)
    );
}

#[test]
fn a_rating_moves_its_value_along_the_designs_line() {
    let (_, path) = fixture("rating");
    let mut career = Career::open(&path).unwrap();
    let made = career.set_field("car", 3, "rating", "4.3").unwrap();
    assert_eq!(made.len(), 2);
    let car = career.view("car").unwrap();
    let Cell::Real(v) = cell(&car, 3, "value").value else {
        panic!("value is a number");
    };
    assert!((v - 650.0).abs() < 0.01, "{v}");
    assert!(car.row(3).unwrap().label.ends_with(" Low Speed Downforce"));
    assert!(car.rows.iter().all(|r| !r.label.contains("DEPRECATED")));
}

fn stat(career: &Career, row: i64) -> (f64, f64) {
    let car = career.view("car").unwrap();
    let read = |field| cell(&car, row, field).value.real().unwrap();
    (read("value"), read("rating"))
}

fn near((value, rating): (f64, f64), want: (f64, f64)) {
    assert!(
        (value - want.0).abs() < 1e-6 && (rating - want.1).abs() < 1e-6,
        "{value} {rating} is not {want:?}"
    );
}

#[test]
fn a_step_moves_a_score_and_its_figure_up_to_the_limits() {
    let (_, path) = fixture("step");
    let mut career = Career::open(&path).unwrap();
    assert_eq!(career.step_score(3, false, 5.0).unwrap().len(), 2);
    near(stat(&career, 3), (503.2, 4.0064));
    career.step_score(3, false, -25.0).unwrap();
    near(stat(&career, 3), (478.2, 3.9564));
    career.step_score(3, false, 9000.0).unwrap();
    near(stat(&career, 3), (1000.0, 5.0));
    assert!(career.step_score(3, false, 5.0).unwrap().is_empty());
    career.step_score(3, false, -9000.0).unwrap();
    near(stat(&career, 3), (0.0, 3.0));
    let edits = career.edits();
    assert!(career.step_score(3, false, -5.0).unwrap().is_empty());
    assert_eq!(career.edits(), edits);
}

#[test]
fn a_part_step_moves_every_stat_of_that_car_part_and_clamps_each() {
    let (_, path) = fixture("step-part");
    let mut career = Career::open(&path).unwrap();
    career
        .set_raw("Parts_Designs_StatValues", 7, "DesignID", "2")
        .unwrap();
    let view = career.view("car").unwrap();
    let at = view.rows.iter().position(|r| r.id == 3).unwrap();
    let part: Vec<i64> = view.rows[sections::part_rows(&view, at)]
        .iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(part, [3, 7]);
    let others: Vec<(i64, f64)> = view
        .rows
        .iter()
        .filter(|r| !part.contains(&r.id))
        .map(|r| (r.id, stat(&career, r.id).0))
        .collect();
    career.set_field("car", 3, "value", "998").unwrap();
    career.step_score(7, true, 5.0).unwrap();
    near(stat(&career, 3), (1000.0, 5.0));
    assert!((stat(&career, 7).0 - 605.0).abs() < 1e-6);
    for (row, score) in others {
        assert_eq!(stat(&career, row).0, score, "row {row} is another part");
    }
    assert!(career.undoable().unwrap().ends_with(": Score"));
    career.undo().unwrap();
    near(stat(&career, 3), (998.0, 4.996));
    assert!((stat(&career, 7).0 - 600.0).abs() < 1e-6);
}

#[test]
fn quick_steps_all_count_and_save_once_with_one_backup() {
    let (root, path) = fixture("step-quick");
    let mut career = Career::open(&path).unwrap();
    for _ in 0..4 {
        career.step_score(3, false, 5.0).unwrap();
    }
    near(stat(&career, 3), (518.2, 4.0364));
    assert_eq!(career.edits(), 4);
    let mut session = None;
    assert!(career.save_in(&root, &mut session).unwrap().is_some());
    career.step_score(3, false, 5.0).unwrap();
    assert!(career.save_in(&root, &mut session).unwrap().is_none());
    let saved = Career::open(&path).unwrap();
    near(stat(&saved, 3), (523.2, 4.0464));
}

#[test]
fn raw_tables_page_search_and_set() {
    let (_, path) = fixture("raw");
    let mut career = Career::open(&path).unwrap();
    let tables = career.db().tables().unwrap();
    assert!(tables.iter().any(|t| t.name == "Races" && t.rows == 4));
    let page = career
        .db()
        .rows("staff_basicdata", Some("Norris"), 0, 10)
        .unwrap();
    assert_eq!(page.table, "Staff_BasicData");
    assert_eq!((page.total, page.rows.len()), (1, 1));
    assert_eq!(page.rows[0].rowid, 3);
    let page = career.db().rows("Races", None, 1, 2).unwrap();
    assert_eq!((page.total, page.rows.len(), page.rows[0].rowid), (4, 2, 2));
    assert!(
        page.columns
            .iter()
            .any(|c| c.name == "TrackID" && c.refs.as_ref().is_some_and(|r| r.0 == "Races_Tracks"))
    );
    career.set_raw("races_tracks", 10, "name", "Sepang").unwrap();
    assert_eq!(career.changes()[0].before, Cell::Text("Silverstone".into()));
    career.discard().unwrap();
    assert!(career.changes().is_empty());
    let page = career
        .db()
        .rows("Races_Tracks", Some("Silverstone"), 0, 10)
        .unwrap();
    assert_eq!(page.total, 1);
}

#[test]
fn export_and_import_a_whole_database() {
    let (root, path) = fixture("export");
    let mut career = Career::open(&path).unwrap();
    let out = root.parent().unwrap().join("career.db");
    career.export(&out).unwrap();
    let conn = rusqlite::Connection::open(&out).unwrap();
    conn.execute("UPDATE Finance_TeamBalance SET Balance = 5 WHERE TeamID = 1", [])
        .unwrap();
    drop(conn);
    career.import(&out).unwrap();
    assert!(career.dirty());
    career.save(&root).unwrap();
    let again = Career::open(&path).unwrap();
    assert_eq!(
        cell(&again.view("teams").unwrap(), 1, "balance").value,
        Cell::Int(5)
    );
    let junk = root.parent().unwrap().join("junk.db");
    std::fs::write(&junk, b"not sqlite").unwrap();
    assert!(career.import(&junk).is_err());
}

#[test]
fn real_saves_open_in_every_section_and_save_back() {
    let Ok(dir) = std::env::var(REAL) else {
        eprintln!("skipped: set {REAL} to a folder of F1 Manager 2024 saves");
        return;
    };
    let t = temp("real-career");
    for listed in saves::list(std::path::Path::new(&dir)) {
        let path = t.join(listed.path.file_name().unwrap());
        std::fs::copy(&listed.path, &path).unwrap();
        let mut career = Career::open(&path).unwrap();
        for s in sections::list() {
            let id = s.id;
            let view = career
                .view(id)
                .unwrap_or_else(|e| panic!("{}: {id}: {e}", listed.name));
            assert!(!view.rows.is_empty(), "{}: {id} has no rows", listed.name);
            for c in &view.children {
                let list = format!("{id}/{}/{}", c.key, view.rows[0].id);
                career
                    .view(&list)
                    .unwrap_or_else(|e| panic!("{}: {list}: {e}", listed.name));
            }
        }
        let teams = career.teams().unwrap();
        assert!(
            teams
                .iter()
                .filter(|t| t.formula == 1)
                .all(|t| t.colour.is_some()),
            "{}: an F1 team has no colour",
            listed.name
        );
        assert_eq!(teams.iter().filter(|t| t.player).count(), 1);
        let drivers = career.view("drivers").unwrap();
        let first = drivers.rows[0].id;
        career.set_field("drivers", first, "first", "Swofty").unwrap();
        let team = career.view("teams").unwrap().rows[0].id;
        career.set_field("teams", team, "balance", "123456789").unwrap();
        let seat = cell(&drivers, first, "team").value.clone();
        let (fresh, _) = career.add_row("drivers", None).unwrap();
        let (twin, _) = career.add_row("drivers", Some(first)).unwrap();
        career.swap_seats(fresh, first).unwrap();
        career.remove_row("drivers", twin).unwrap();
        for kind in ["chiefs", "engineers", "aero", "directors"] {
            let (id, _) = career
                .add_row(kind, None)
                .unwrap_or_else(|e| panic!("{}: new {kind}: {e}", listed.name));
            career.remove_row(kind, id).unwrap();
        }
        let meta = career.meta().unwrap();
        career.save(&t.join("data")).unwrap();
        let again = Career::open(&path).unwrap();
        assert_eq!(
            cell(&again.view("drivers").unwrap(), first, "first").text,
            "Swofty"
        );
        assert_eq!(
            cell(&again.view("teams").unwrap(), team, "balance").value,
            Cell::Int(123_456_789)
        );
        assert_eq!(cell(&again.view("drivers").unwrap(), fresh, "team").value, seat);
        let numbered: bool = again
            .db()
            .conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM Staff_DriverNumbers WHERE CurrentHolder = ?1)",
                [fresh],
                |r| r.get(0),
            )
            .unwrap();
        assert!(numbered, "{}: the new F1 driver has no number", listed.name);
        let after = again.meta().unwrap();
        assert_eq!(
            (
                after.day,
                after.team_id,
                &after.team,
                after.current_race,
                after.track_id
            ),
            (
                meta.day,
                meta.team_id,
                &meta.team,
                meta.current_race,
                meta.track_id
            ),
            "{}: the description of an unchanged career moved",
            listed.name
        );
        assert_ne!(after.checksum, meta.checksum);
        let (written, original) = (saves::read(&path).unwrap(), saves::read(&listed.path).unwrap());
        assert_eq!(
            after.checksum,
            crate::game_folder::baseline::hex(&md5_of(&written.db)),
            "{}: the description's checksum is not the MD5 of the database written",
            listed.name
        );
        assert_eq!(written.older, original.older);
        for index in [0, 1] {
            assert_eq!(
                written.gvas.get("m_metadataBackup", index),
                original.gvas.get("m_metadataBackup", index),
                "{}: backup description {index} moved",
                listed.name
            );
        }
    }
    std::fs::remove_dir_all(&t).ok();
}
