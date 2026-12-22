-- Last step: the marker takes the season's identity. created, custom_team and progressive stay (the caller rewrites progressive).
INSERT OR REPLACE INTO main.Swofty_Career (Key, Value) SELECT Key, Value FROM s.Swofty_Career WHERE Key NOT IN ('created', 'custom_team', 'progressive');
DROP TABLE IF EXISTS temp._ctx; DROP TABLE IF EXISTS temp._cat; DROP TABLE IF EXISTS temp._keep; DROP TABLE IF EXISTS temp._ai; DROP TABLE IF EXISTS temp._grid;
DROP TABLE IF EXISTS temp._mine; DROP TABLE IF EXISTS temp._junior; DROP TABLE IF EXISTS temp._hidden; DROP TABLE IF EXISTS temp._new_staff; DROP TABLE IF EXISTS temp._pace_reset; DROP TABLE IF EXISTS temp._pace_follow;
