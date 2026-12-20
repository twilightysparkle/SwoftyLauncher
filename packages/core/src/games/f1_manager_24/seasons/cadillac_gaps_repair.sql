INSERT OR IGNORE INTO Races_PitCrewStandings (SeasonID,TeamID,Points,Position,LastPointsChange,LastPositionChange,RaceFormula)
 SELECT s.SeasonID,32,0,(SELECT COUNT(*) FROM Races_PitCrewStandings x WHERE x.SeasonID=s.SeasonID AND x.RaceFormula=1 AND x.TeamID<>32 AND x.Position>0)+1,0,0,1
 FROM (SELECT DISTINCT SeasonID FROM Races_PitCrewStandings WHERE RaceFormula=1) s
 WHERE NOT EXISTS (SELECT 1 FROM Races_PitCrewStandings y WHERE y.SeasonID=s.SeasonID AND y.TeamID=32 AND y.RaceFormula=1);
INSERT OR IGNORE INTO Teams_Colours (ColourID,TeamID,Colour)
 SELECT k-1,32,c FROM (SELECT 1 k,4279571742 c UNION ALL SELECT 2,4285822068 UNION ALL SELECT 3,4292937216)
 WHERE NOT EXISTS (SELECT 1 FROM Teams_Colours WHERE TeamID=32);
INSERT INTO Teams_Colours (TeamID,Colour)
 SELECT 32,c FROM (SELECT 1 k,4279571742 c UNION ALL SELECT 2,4285822068 UNION ALL SELECT 3,4292937216)
 WHERE (SELECT COUNT(*) FROM Teams_Colours WHERE TeamID=32) < k;
INSERT OR IGNORE INTO Parts_Designs_BuildingEffects (DesignID,PartStat,BuildingType,Value)
 SELECT c.DesignID,e.PartStat,e.BuildingType,e.Value FROM Parts_Designs c
 JOIN Parts_Designs_BuildingEffects e ON e.DesignID=(SELECT MIN(h.DesignID) FROM Parts_Designs h WHERE h.TeamID=7 AND h.PartType=c.PartType AND h.DesignID NOT BETWEEN 90000 AND 90008)
 WHERE c.TeamID=32 AND c.DesignID BETWEEN 90003 AND 90008
 AND EXISTS (SELECT 1 FROM Parts_Designs_StatValues v WHERE v.DesignID=c.DesignID AND v.PartStat=e.PartStat)
 AND NOT EXISTS (SELECT 1 FROM Parts_Designs_BuildingEffects o WHERE o.DesignID=c.DesignID AND o.PartStat=e.PartStat AND o.BuildingType=e.BuildingType);
INSERT OR IGNORE INTO Parts_Designs_StaffEffects (DesignID,PartStat,StaffType,Value)
 SELECT c.DesignID,e.PartStat,e.StaffType,e.Value FROM Parts_Designs c
 JOIN Parts_Designs_StaffEffects e ON e.DesignID=(SELECT MIN(h.DesignID) FROM Parts_Designs h WHERE h.TeamID=7 AND h.PartType=c.PartType AND h.DesignID NOT BETWEEN 90000 AND 90008)
 WHERE c.TeamID=32 AND c.DesignID BETWEEN 90003 AND 90008
 AND EXISTS (SELECT 1 FROM Parts_Designs_StatValues v WHERE v.DesignID=c.DesignID AND v.PartStat=e.PartStat)
 AND NOT EXISTS (SELECT 1 FROM Parts_Designs_StaffEffects o WHERE o.DesignID=c.DesignID AND o.PartStat=e.PartStat AND o.StaffType=e.StaffType);
INSERT OR IGNORE INTO Teams_Custom_Livery (LiveryType,DecalMaskIndex,MaskRColorColour1,MaskRColorColour2,MaskRColorGradientRangeClampX,MaskRColorGradientRangeClampY,MaskRColorGradient,MaskRColorMaterial,MaskGColorColour1,MaskGColorColour2,MaskGColorGradientRangeClampX,MaskGColorGradientRangeClampY,MaskGColorGradient,MaskGColorMaterial,MaskBColorColour1,MaskBColorColour2,MaskBColorGradientRangeClampX,MaskBColorGradientRangeClampY,MaskBColorGradient,MaskBColorMaterial,DecalLayout)
 SELECT LiveryType,0,4279571742,4279571742,0.0,1.0,'Solid','Gloss',4285822068,4285822068,0.0,1.0,'Solid','Gloss',4292937216,4292937216,0.0,1.0,'Solid','Gloss',
  CASE LiveryType WHEN 0 THEN 'DefaultCar' WHEN 1 THEN 'DefaultCharacterLayout' WHEN 2 THEN 'None' ELSE 'DefaultHelmetLayout' END
 FROM (SELECT 0 AS LiveryType UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4) t
 WHERE NOT EXISTS (SELECT 1 FROM Teams_Custom_Livery x WHERE x.LiveryType=t.LiveryType);
