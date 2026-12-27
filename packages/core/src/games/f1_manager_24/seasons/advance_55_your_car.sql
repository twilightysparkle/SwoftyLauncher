-- your_car=follow (not Create a Team): the real change of the player's own team, expertise += (s - v), chassis designs by the same amount.
DROP TABLE IF EXISTS temp._dx;
CREATE TEMP TABLE _dx AS SELECT m.TeamID, m.PartType, m.PartStat, ss.Expertise - vv.Expertise AS dx
  FROM main.Parts_TeamExpertise m JOIN s.Parts_TeamExpertise ss ON ss.TeamID = m.TeamID AND ss.PartType = m.PartType AND ss.PartStat = m.PartStat
  JOIN v.Parts_TeamExpertise vv ON vv.TeamID = ss.TeamID AND vv.PartType = ss.PartType AND vv.PartStat = ss.PartStat
  WHERE m.TeamID IN (SELECT TeamID FROM temp._pace_follow) AND ss.Expertise IS NOT vv.Expertise;
UPDATE main.Parts_Designs_StatValues AS m SET Value = m.Value + x.dx, UnitValue = m.UnitValue + x.dx * CASE x.ps WHEN 7 THEN 0.002 WHEN 8 THEN 0.002 WHEN 9 THEN 0.001 ELSE 0.1 END, ExpertiseEffect = m.ExpertiseEffect + x.dx / 800.0
  FROM (SELECT d.DesignID AS did, e.PartStat AS ps, e.dx AS dx FROM main.Parts_Designs d JOIN temp._dx e ON e.TeamID = d.TeamID AND e.PartType = d.PartType
        WHERE d.PartType BETWEEN 3 AND 8 AND d.DesignID IN (SELECT DesignID FROM main.Parts_CarLoadout WHERE TeamID = d.TeamID AND DesignID IS NOT NULL)) AS x
  WHERE m.DesignID = x.did AND m.PartStat = x.ps;
UPDATE main.Parts_TeamExpertise AS m SET Expertise = m.Expertise + x.dx, SeasonStartExpertise = m.SeasonStartExpertise + x.dx
  FROM temp._dx AS x WHERE m.TeamID = x.TeamID AND m.PartType = x.PartType AND m.PartStat = x.PartStat;
DROP TABLE temp._dx;
