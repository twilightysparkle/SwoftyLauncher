SELECT p.Day FROM main.Player_State p
WHERE p.CurrentSeason = 2021
  AND (SELECT count(*) FROM main.Races WHERE SeasonID = 2021 AND TrackID IN (2, 5, 9, 10, 12, 13, 14, 21, 24)) = 9
  AND (SELECT count(DISTINCT TrackID) FROM main.Races WHERE SeasonID = 2021 AND TrackID IN (2, 5, 9, 10, 12, 13, 14, 21, 24)) = 9
  AND NOT EXISTS (SELECT 1 FROM main.Races WHERE SeasonID = 2021 AND TrackID NOT IN (2, 5, 9, 10, 12, 13, 14, 21, 24, 38))
  AND NOT EXISTS (SELECT 1 FROM main.Races WHERE SeasonID = 2021 AND State <> 0)
  AND NOT EXISTS (SELECT 1 FROM main.Races r WHERE r.SeasonID = 2021 AND (
    EXISTS (SELECT 1 FROM main.Races_PracticeResults x WHERE x.RaceID = r.RaceID)
    OR EXISTS (SELECT 1 FROM main.Races_QualifyingResults x WHERE x.RaceID = r.RaceID)
    OR EXISTS (SELECT 1 FROM main.Races_Results x WHERE x.RaceID = r.RaceID)))
