import type { Theme } from "vitepress";
import DefaultTheme from "vitepress/theme-without-fonts";
import Layout from "./Layout.vue";
import Landing from "./components/Landing.vue";
import Home from "./components/home/Home.vue";
import Example from "./components/Example.vue";
import Split from "./components/Split.vue";
import DmcaForm from "./components/DmcaForm.vue";
import "./styles/flash.css";
import "./styles/docs.css";
import "./styles/landing.css";
import "./styles/home.css";
import "./styles/examples.css";

export default {
  extends: DefaultTheme,
  Layout,
  enhanceApp({ app }) {
    app.component("Landing", Landing);
    app.component("Home", Home);
    app.component("Example", Example);
    app.component("Split", Split);
    app.component("DmcaForm", DmcaForm);
  },
} satisfies Theme;
