-- Only when s has Swofty_Calendar_Extra (a season with a double round at one track), after advance_70_calendar.sql.
INSERT INTO main.Races (SeasonID, Day, TrackID, State, RainPractice, TemperaturePractice, WeatherStatePractice, RainQualifying, TemperatureQualifying, WeatherStateQualifying, RainRace, TemperatureRace, WeatherStateRace, WeekendType)
  SELECT (SELECT v FROM temp._p WHERE k = 'to'), e.Day, e.TrackID, 0, f.RainPractice, f.TemperaturePractice, f.WeatherStatePractice, f.RainQualifying, f.TemperatureQualifying, f.WeatherStateQualifying,
    f.RainRace, f.TemperatureRace, f.WeatherStateRace, e.WeekendType
  FROM s.Swofty_Calendar_Extra e LEFT JOIN main.Races f ON f.SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND f.TrackID = e.TrackID AND f.Day = (SELECT MIN(Day) FROM main.Races WHERE SeasonID = (SELECT v FROM temp._p WHERE k = 'to') AND TrackID = e.TrackID)
  WHERE f.RaceID IS NOT NULL ORDER BY e.Day;
