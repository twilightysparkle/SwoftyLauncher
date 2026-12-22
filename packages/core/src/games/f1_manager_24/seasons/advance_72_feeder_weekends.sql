-- calendar=real: the tracks F2 and F3 race at, where the season differs from the one applied before.
UPDATE main.Races_Tracks AS m SET IsF2Race = ss.IsF2Race FROM v.Races_Tracks AS vv, s.Races_Tracks AS ss
  WHERE m.TrackID = ss.TrackID AND vv.TrackID = ss.TrackID AND ss.IsF2Race IS NOT vv.IsF2Race;
UPDATE main.Races_Tracks AS m SET IsF3Race = ss.IsF3Race FROM v.Races_Tracks AS vv, s.Races_Tracks AS ss
  WHERE m.TrackID = ss.TrackID AND vv.TrackID = ss.TrackID AND ss.IsF3Race IS NOT vv.IsF3Race;
INSERT OR IGNORE INTO main.Races_FeederSeries_RaceLength (TrackID, RaceFormula, SprintLength, FeatureLength)
  SELECT TrackID, RaceFormula, SprintLength, FeatureLength FROM s.Races_FeederSeries_RaceLength
  WHERE TrackID IN (SELECT TrackID FROM main.Races_Tracks);
