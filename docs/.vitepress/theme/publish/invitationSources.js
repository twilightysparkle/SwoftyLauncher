import { gameName } from "./games.js";
import { plural } from "./parts.js";
import { date } from "./format.js";

const addonInvites = {
  list: "/v1/me/publisher-invites",
  present: (i) => ({
    key: `addon-${i.id}`,
    id: i.id,
    source: "/v1/me/publisher-invites",
    answers: "/v1/publisher-invites",
    addon: i.addon,
    to: i.to ?? null,
    icon: i.addon.icon,
    blank: "box",
    title: i.addon.name,
    about: i.addon.name,
    by: i.by,
    line: `${i.by.name} invited ${i.to?.name ?? "you"} to publish it with them.`,
    note: `${gameName(i.addon.game)} · open until ${date(i.expires_at)}`,
    can_accept: i.can_accept,
  }),
};

const groupInvites = {
  list: "/v1/me/group-invites",
  present: (i) => ({
    key: `group-${i.id}`,
    id: i.id,
    source: "/v1/me/group-invites",
    answers: "/v1/group-invites",
    group: i.group,
    icon: i.group.avatar,
    blank: "user",
    title: i.group.name,
    about: i.group.name,
    by: i.by,
    line: `${i.by.name} invited you to join this publisher.`,
    note: `${plural(i.group.members, "member")} · open until ${date(i.expires_at)}`,
    can_accept: i.can_accept,
  }),
};

export const invitationSources = (me) => [
  ...(me?.publisher_invites !== undefined ? [addonInvites] : []),
  ...(me?.group_invites !== undefined ? [groupInvites] : []),
];
