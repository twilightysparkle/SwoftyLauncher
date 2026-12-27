define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const VARIANTS = ["small-light", "small-dark", "medium", "large", "large-dark", "minimap", "sectors", "speed", "background"];
    const images = new Map();
    const sources = { flag: new Map(), photos: new Map() };
    const custom = new Map();
    const COUNTRY_ALIASES = {
        unitedstates: "usa", unitedstatesofamerica: "usa", us: "usa", america: "usa",
        unitedkingdom: "britain", greatbritain: "britain", uk: "britain", england: "britain",
        unitedarabemirates: "abudhabi", uae: "abudhabi", holland: "netherlands",
    };
    let stockFlag = null;
    let gate = () => true;
    let movedStaff = () => null;
    let none = null;

    function texture(url) {
        return "'" + url + "'";
    }

    function find(key) {
        const entry = images.get(key);
        return entry ? entry.url : null;
    }

    function wrap(module, name, keyOf, asTexture, sourceOf, blank) {
        const original = module && module[name];
        if (typeof original !== "function" || original.__swofty)
            return null;
        const wrapped = function () {
            if (images.size) {
                try {
                    const entry = images.get(keyOf.apply(null, arguments));
                    if (entry && entry.game)
                        return entry.url;
                    if (entry && entry.url)
                        return asTexture ? texture(entry.url) : entry.url;
                }
                catch (e) { }
            }
            if (sourceOf) {
                const source = sourceOf(arguments[0]);
                if (source !== undefined) {
                    const args = Array.prototype.slice.call(arguments);
                    args[0] = source;
                    return original.apply(this, args);
                }
            }
            if (blank && none && blank.has(Number(arguments[0])))
                return asTexture ? texture(none) : none;
            return original.apply(this, arguments);
        };
        wrapped.__swofty = true;
        module[name] = wrapped;
        return original;
    }

    function sourceOf(kind) {
        return (id) => {
            if (!gate(id))
                return undefined;
            const entry = sources[kind].get(Number(id));
            return entry ? entry.source : undefined;
        };
    }

    function compact(name) {
        return String(name || "").toLowerCase().replace(/[^a-z]/g, "");
    }

    function trackForCountry(country) {
        const wanted = compact(country);
        if (!wanted || !stockFlag)
            return null;
        const target = COUNTRY_ALIASES[wanted] || wanted;
        for (let id = 1; id <= 26; id++) {
            let flag = "";
            try {
                flag = String(stockFlag(id) || "");
            }
            catch (e) {
                return null;
            }
            if (compact(flag.substring(flag.lastIndexOf("/") + 1).replace(/^flag/, "")) === target)
                return id;
        }
        return null;
    }

    function takeFrom(kind, id, source, owner) {
        const map = sources[kind];
        const key = Number(id);
        const previous = map.get(key);
        if (previous && previous.owner !== owner)
            log.core.warn(kind + " of track " + key + ": " + owner + " replaces " + previous.owner);
        const entry = { owner, source: Number(source) };
        map.set(key, entry);
        return { remove() { if (map.get(key) === entry) map.delete(key); } };
    }

    function flagFrom(id, source, owner) {
        return takeFrom("flag", id, source, owner);
    }

    function photosFrom(id, source, owner) {
        return takeFrom("photos", id, source, owner);
    }

    function customTrack(id, owner) {
        const key = Number(id);
        const entry = { owner };
        custom.set(key, entry);
        return { remove() { if (custom.get(key) === entry) custom.delete(key); } };
    }

    function setNone(url) {
        none = url || null;
    }

    function setGate(fn) {
        gate = typeof fn === "function" ? fn : () => true;
    }

    function variant(type) {
        const v = VARIANTS[Number(type)];
        return v || "medium";
    }

    function installTracks(TrackUtil) {
        wrap(TrackUtil, "getTrackImage", (id, type) => "track." + id + ".minimap." + variant(type === undefined ? 2 : type), false, undefined, custom);
        const photos = sourceOf("photos");
        wrap(TrackUtil, "getTextureURLForTrackImage", (id) => "track." + id + ".banner", true, photos, custom);
        wrap(TrackUtil, "getTextureURLForLargeTrackImage", (id) => "track." + id + ".background", true, photos, custom);
        const flag = wrap(TrackUtil, "getFlagTexture", (id) => "track." + id + ".flag", true, sourceOf("flag"), custom);
        if (flag)
            stockFlag = flag;
        wrap(TrackUtil, "getTextureURLForScenarioImage", (id, deluxe) => "track." + id + (deluxe ? ".scenario-deluxe" : ".scenario"), true, photos, custom);
    }

    function installTeams(TeamLogoConfig) {
        wrap(TeamLogoConfig, "getSmallIconURLForFTeam", (id) => "team." + id + ".logo-small", true);
        const stockIcon = wrap(TeamLogoConfig, "getIconURLForFTeam", (id) => "team." + id + ".logo", true);
        wrap(TeamLogoConfig, "getLargeIconURLForFTeam", (id) => "team." + id + ".logo-large", true);
        return stockIcon && stockIcon.bind(TeamLogoConfig);
    }

    function installInboxTeamLogos(Texture, stockIcon) {
        const proto = Texture && Texture.Texture && Texture.Texture.prototype;
        const original = proto && proto.render;
        if (typeof original !== "function" || original.__swoftyInbox || typeof stockIcon !== "function")
            return;

        const teamByPath = new Map();
        for (let team = 1; team <= 10; team++) {
            const path = stockIcon(team);
            if (typeof path === "string" && path.startsWith("TeamLogos/Standard/"))
                teamByPath.set(path, team);
        }
        const wrapped = function (props, state, context) {
            // Mail items arrive with a stock texture path from the game's data store.
            if (props && props.rootClassName === "InboxItem_texture") {
                const team = teamByPath.get(props.src);
                const entry = team === undefined ? null : images.get("team." + team + ".logo");
                if (entry)
                    props = Object.assign({}, props, { src: entry.game ? entry.url : texture(entry.url) });
            }
            return original.call(this, props, state, context);
        };
        wrapped.__swoftyInbox = true;
        proto.render = wrapped;
    }

    // A season start can give one of the season's people another staff id, `[the season's id, the career's id]`. The
    // season's own records (`seasonal`) still name the old one, which someone else in that career holds.
    function setMovedStaff(fn) {
        movedStaff = typeof fn === "function" ? fn : () => null;
    }

    function staffImage(id, part) {
        const key = (n) => "staff." + n + "." + part;
        let entry = images.get(key(id));
        for (const [old, now] of movedStaff() || []) {
            if (now === Number(id)) {
                const theirs = images.get(key(old));
                if (theirs && theirs.seasonal)
                    return theirs;
            }
            else if (old === Number(id) && entry && entry.seasonal) {
                entry = undefined;
            }
        }
        return entry;
    }

    const NO_BODY = /(^|\/)(MissingBody|Free_Driver_[A-Za-z_]+)$/;

    // The game has a suit only for the people in its own photo list. Anyone else in a team gets no body, or the one of a
    // person without a team, so theirs comes from the game's table of team suits.
    function teamBody(DS, id) {
        const staff = ["Staff", String(id)];
        const team = Number(DS.getValue(staff, "teamID"));
        if (!(team >= 1 && team <= 10))
            return null;
        const photo = staff.concat("Photo");
        if (DS.getValue(photo, "IsCustomSuit"))
            return null;
        const role = Number(DS.getValue(staff, "staffType")) === 0 ? "0" : "1";
        const gender = String(Number(DS.getValue(staff, "gender")) || 0);
        const suits = ["StaffConstants", "Overalls", "F1", String(team), role, gender];
        const type = DS.getValue(photo, "BodyType");
        const types = type === undefined || type === null ? ["0", "1", "2"] : [String(type), "0", "1", "2"];
        for (const t of types) {
            const body = DS.getValue(suits, t);
            if (typeof body === "string" && body && !NO_BODY.test(body))
                return body;
        }
        return null;
    }

    function missingSuit(DS, props, state) {
        const othersTeam = props.overwriteBodyImageTeam !== undefined && props.overwriteBodyImageTeam !== null;
        if (!DS || othersTeam || (state && (state.customSuit || (state.bodyImage && !NO_BODY.test(state.bodyImage)))))
            return null;
        try {
            return teamBody(DS, props.staffId);
        }
        catch (e) {
            return null;
        }
    }

    function installStaff(CharacterImage, DataStore) {
        const proto = CharacterImage && CharacterImage.CharacterImage && CharacterImage.CharacterImage.prototype;
        const original = proto && proto.render;
        if (typeof original !== "function" || original.__swoftyStaff)
            return false;
        const wrapped = function (props, state, context) {
            if (images.size && props && props.staffId !== undefined && props.staffId !== null && props.staffId !== -1) {
                try {
                    const face = staffImage(props.staffId, "face");
                    const body = staffImage(props.staffId, "body");
                    const suit = face && !body ? missingSuit(DataStore, props, state) : null;
                    if (face || body) {
                        state = Object.assign({}, state);
                        if (suit)
                            state.bodyImage = suit;
                        if (face)
                            state.faceImage = face.game ? face.url : texture(face.url);
                        if (body)
                            state.bodyImage = body.game ? body.url : texture(body.url);
                    }
                }
                catch (e) { }
            }
            return original.call(this, props, state, context);
        };
        wrapped.__swoftyStaff = true;
        proto.render = wrapped;
        return true;
    }

    const GAME_PATH = /^[A-Za-z0-9_]+(\/[A-Za-z0-9_-]+)+$/;

    function set(key, url, owner, game, seasonal) {
        if (typeof key !== "string" || !key || typeof url !== "string" || !url) {
            log.core.warn("image record " + key + " from " + owner + " has no file");
            return null;
        }
        if (game && !GAME_PATH.test(url)) {
            log.core.warn("image record " + key + " from " + owner + ": " + url + " is not a game image path");
            return null;
        }
        const previous = images.get(key);
        if (previous && previous.owner !== owner)
            log.core.warn("image " + key + ": " + owner + " replaces " + previous.owner);
        const entry = { owner, url, game: !!game, seasonal: !!seasonal };
        images.set(key, entry);
        return { remove() { if (images.get(key) === entry) images.delete(key); } };
    }

    function removeOwner(owner) {
        for (const [key, entry] of Array.from(images.entries())) {
            if (entry.owner === owner)
                images.delete(key);
        }
        for (const map of Object.values(sources)) {
            for (const [key, entry] of Array.from(map.entries())) {
                if (entry.owner === owner)
                    map.delete(key);
            }
        }
    }

    function teamLogos(id) {
        return {
            small: find("team." + id + ".logo-small"),
            medium: find("team." + id + ".logo"),
            large: find("team." + id + ".logo-large"),
        };
    }

    exports.VARIANTS = VARIANTS;
    exports.installTracks = installTracks;
    exports.installTeams = installTeams;
    exports.installInboxTeamLogos = installInboxTeamLogos;
    exports.installStaff = installStaff;
    exports.setMovedStaff = setMovedStaff;
    exports.set = set;
    exports.flagFrom = flagFrom;
    exports.photosFrom = photosFrom;
    exports.setGate = setGate;
    exports.customTrack = customTrack;
    exports.setNone = setNone;
    exports.trackForCountry = trackForCountry;
    exports.find = find;
    exports.removeOwner = removeOwner;
    exports.teamLogos = teamLogos;
    exports.keys = () => Array.from(images.keys());
});
