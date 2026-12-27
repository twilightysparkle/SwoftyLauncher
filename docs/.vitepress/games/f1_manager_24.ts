import type { Game } from "../theme/types";
import { launcher, releases } from "./shared";

export default {
  id: "f1_manager_24",
  name: "F1 Manager 2024",
  title: "Swofty Launcher",
  icon: "sliders",
  accent: "#e8102e",
  prefix: "/f1-manager-2024/",
  landing: "/f1-manager-2024/",
  docs: "/f1-manager-2024/guide/",
  store: "https://store.steampowered.com/app/2591280/",
  disclaimer: "Not affiliated with Frontier Developments or Formula 1.",
  tabs: [
    {
      id: "users",
      text: "Users",
      icon: "book",
      groups: [
        {
          text: "Getting started",
          items: [
            { text: "Introduction", link: "/f1-manager-2024/guide/" },
            { text: "Playing with the launcher", link: "/f1-manager-2024/guide/playing" },
          ],
        },
        {
          text: "In the launcher",
          items: [
            { text: "DB Editor", link: "/f1-manager-2024/guide/db-editor" },
            { text: "Seasons", link: "/f1-manager-2024/guide/seasons" },
            { text: "Custom tracks", link: "/f1-manager-2024/guide/tracks" },
            { text: "Multiplayer Career", link: "/f1-manager-2024/guide/multiplayer" },
          ],
        },
        launcher,
        releases,
      ],
    },
    {
      id: "developers",
      text: "Developers",
      icon: "code",
      mono: true,
      groups: [
        {
          text: "The standard library",
          items: [
            { text: "Records and registries", link: "/f1-manager-2024/std/", icon: "file" },
            { text: "Layers", link: "/f1-manager-2024/std/layers", icon: "file" },
            { text: "Conflicts", link: "/f1-manager-2024/std/conflicts", icon: "file" },
            { text: "Scopes", link: "/f1-manager-2024/std/scopes", icon: "file" },
            { text: "Native capabilities", link: "/f1-manager-2024/std/native", icon: "file" },
          ],
        },
        {
          text: "Start here",
          items: [
            { text: "Your first addon", link: "/f1-manager-2024/addons/", icon: "file" },
            { text: "The template", link: "/f1-manager-2024/addons/template", icon: "file" },
            { text: "swofty.json", link: "/f1-manager-2024/addons/manifest", icon: "file" },
          ],
        },
        {
          text: "Next version",
          items: [
            { text: "What an addon can do", link: "/f1-manager-2024/preview/", icon: "file" },
            { text: "Native plugins", link: "/f1-manager-2024/preview/native-plugins", icon: "file" },
            { text: "std.native", link: "/f1-manager-2024/preview/std-native", icon: "file" },
            { text: "swofty.json", link: "/f1-manager-2024/preview/swofty-json", icon: "file" },
            { text: "Tracks", link: "/f1-manager-2024/preview/tracks", icon: "file" },
          ],
        },
        {
          text: "Registries",
          items: [
            { text: "track", link: "/f1-manager-2024/registries/track", icon: "file" },
            { text: "db", link: "/f1-manager-2024/registries/db", icon: "file" },
            { text: "career", link: "/f1-manager-2024/registries/career", icon: "file" },
            { text: "car.look", link: "/f1-manager-2024/registries/car-look", icon: "file" },
            { text: "race.rules", link: "/f1-manager-2024/registries/race-rules", icon: "file" },
            { text: "car.data", link: "/f1-manager-2024/registries/car-data", icon: "file" },
            { text: "car.wheels", link: "/f1-manager-2024/registries/car-wheels", icon: "file" },
            { text: "movie", link: "/f1-manager-2024/registries/movie", icon: "file" },
            { text: "string", link: "/f1-manager-2024/registries/string", icon: "file" },
            { text: "image", link: "/f1-manager-2024/registries/image", icon: "file" },
            { text: "colour", link: "/f1-manager-2024/registries/colour", icon: "file" },
            { text: "font", link: "/f1-manager-2024/registries/font", icon: "file" },
            { text: "ui.element", link: "/f1-manager-2024/registries/ui-element", icon: "file" },
            { text: "menu.page", link: "/f1-manager-2024/registries/menu-page", icon: "file" },
            { text: "menu.entry", link: "/f1-manager-2024/registries/menu-entry", icon: "file" },
            { text: "option", link: "/f1-manager-2024/registries/option", icon: "file" },
          ],
        },
        {
          text: "Runtime",
          items: [
            { text: "load(std)", link: "/f1-manager-2024/runtime/", icon: "file" },
            { text: "std.race", link: "/f1-manager-2024/runtime/race", icon: "file" },
            { text: "std.events", link: "/f1-manager-2024/runtime/events", icon: "file" },
            { text: "std.ui", link: "/f1-manager-2024/runtime/ui", icon: "file" },
            { text: "std.menu", link: "/f1-manager-2024/runtime/menu", icon: "file" },
          ],
        },
        {
          text: "Catalogues",
          items: [
            { text: "Element keys", link: "/f1-manager-2024/catalogues/elements", icon: "file" },
            { text: "Image keys", link: "/f1-manager-2024/catalogues/images", icon: "file" },
          ],
        },
        {
          text: "More",
          items: [
            { text: "Pak files", link: "/f1-manager-2024/addons/paks", icon: "file" },
            { text: "Internals", link: "/f1-manager-2024/internals", icon: "file" },
          ],
        },
      ],
    },
  ],
} satisfies Game;
