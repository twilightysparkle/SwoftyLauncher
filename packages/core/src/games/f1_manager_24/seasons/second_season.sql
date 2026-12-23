CREATE TEMP TABLE _w AS SELECT TrackID, RainPractice, TemperaturePractice, WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, TemperatureRace, WeatherStateRace
  FROM (SELECT *, row_number() OVER (PARTITION BY TrackID ORDER BY SeasonID DESC, Day) AS r FROM main.Races WHERE SeasonID IN (2020, 2021)) WHERE r = 1;
DELETE FROM main.Sponsorship_RaceBonuses WHERE RaceID IN (SELECT RaceID FROM main.Races WHERE SeasonID = 2021);
DELETE FROM main.Parts_InspectionResults WHERE RaceID IN (SELECT RaceID FROM main.Races WHERE SeasonID = 2021);
DELETE FROM main.Save_Weekend WHERE RaceID IN (SELECT RaceID FROM main.Races WHERE SeasonID = 2021);
DELETE FROM main.Races WHERE SeasonID = 2021;
UPDATE sqlite_sequence SET seq = (SELECT COALESCE(MAX(RaceID), 0) FROM main.Races) WHERE name = 'Races';
INSERT INTO main.Races (SeasonID, Day, TrackID, State, RainPractice, TemperaturePractice, WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, TemperatureRace, WeatherStateRace, WeekendType)
  SELECT 2021, 44200 + 7 * t.WeekOfYear + t.StartingWeekDay + 2, t.TrackID, 0,
    COALESCE(w.RainPractice, 0), COALESCE(w.TemperaturePractice, (t.TemperatureMin + t.TemperatureMax) / 2), COALESCE(w.WeatherStatePractice, 2),
    COALESCE(w.RainQualifying, 0), COALESCE(w.TemperatureQualifying, (t.TemperatureMin + t.TemperatureMax) / 2), COALESCE(w.WeatherStateQualifying, 2),
    COALESCE(w.RainRace, 0), COALESCE(w.TemperatureRace, (t.TemperatureMin + t.TemperatureMax) / 2), COALESCE(w.WeatherStateRace, 2), t.WeekendType
  FROM main.Races_Templates t LEFT JOIN temp._w w ON w.TrackID = t.TrackID WHERE t.Disabled = 0 ORDER BY 2;
DROP TABLE temp._w;
CREATE TEMP TABLE _c AS SELECT MIN(Day) - (MIN(Day) - 44200) % 7 AS week, MIN(Day) - 7 AS a, MAX(Day) - 14 AS b,
  (SELECT WeeksBeforeFirstRace FROM main.Seasons_PreSeasonTesting ORDER BY PeriodID LIMIT 1) AS weeks,
  (SELECT FirstDayOfWeek FROM main.Seasons_PreSeasonTesting ORDER BY PeriodID LIMIT 1) AS day1,
  (SELECT Length FROM main.Seasons_PreSeasonTesting ORDER BY PeriodID LIMIT 1) AS len,
  (SELECT Day FROM main.Player_State) AS today
  FROM main.Races WHERE SeasonID = 2021;
UPDATE main.Seasons_Deadlines SET Day = (SELECT week - 7 * weeks + day1 FROM temp._c)
  WHERE SeasonID = 2021 AND DeadlineType = 11 AND Day > (SELECT today FROM temp._c);
UPDATE main.Seasons_Deadlines SET Day = (SELECT week - 7 * weeks + day1 + len - 1 FROM temp._c)
  WHERE SeasonID = 2021 AND DeadlineType IN (12, 15) AND Day > (SELECT today FROM temp._c);
UPDATE main.Seasons_Deadlines SET Day = (SELECT week - 7 FROM temp._c)
  WHERE SeasonID = 2021 AND DeadlineType = 1 AND Day > (SELECT today FROM temp._c);
CREATE TEMP TABLE _p AS SELECT row_number() OVER (ORDER BY Day) - 1 AS i, count(*) OVER () AS n
  FROM main.Seasons_Deadlines WHERE SeasonID = 2021 AND DeadlineType = 16
  AND NOT EXISTS (SELECT 1 FROM main.Seasons_Deadlines WHERE SeasonID = 2021 AND DeadlineType = 16 AND Day <= (SELECT today FROM temp._c));
DELETE FROM main.Seasons_Deadlines WHERE SeasonID = 2021 AND DeadlineType = 16 AND EXISTS (SELECT 1 FROM temp._p);
INSERT INTO main.Seasons_Deadlines (SeasonID, DeadlineType, Day)
  SELECT 2021, 16, c.a + CAST(ROUND(p.i * (c.b - c.a) * 1.0 / MAX(p.n - 1, 1)) AS INTEGER) FROM temp._p p, temp._c c;
DROP TABLE temp._p;
DROP TABLE temp._c;
