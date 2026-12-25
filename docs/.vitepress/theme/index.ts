import { defineAsyncComponent } from "vue";
import type { Theme } from "vitepress";
import DefaultTheme from "vitepress/theme-without-fonts";
import Layout from "./Layout.vue";
import Landing from "./components/Landing.vue";
import Home from "./components/home/Home.vue";
import Example from "./components/Example.vue";
import Split from "./components/Split.vue";
import DmcaForm from "./components/DmcaForm.vue";
import TimeTrial from "./tt/TimeTrial.vue";
import "./styles/site.css";
import "./styles/flash.css";
import "./styles/docs.css";
import "./styles/landing.css";
import "./styles/home.css";
import "./styles/examples.css";
import "./styles/tt.css";
import "./styles/publish.css";
import "./styles/addons.css";
import "./styles/surveys.css";

export default {
  extends: DefaultTheme,
  Layout,
  enhanceApp({ app }) {
    app.component("Landing", Landing);
    app.component("Home", Home);
    app.component("TimeTrial", TimeTrial);
    app.component("AddonBrowser", defineAsyncComponent(() => import("./addons/AddonBrowser.vue")));
    app.component("SharedProfile", defineAsyncComponent(() => import("./shares/SharedProfile.vue")));
    app.component("SurveysPage", defineAsyncComponent(() => import("./surveys/SurveysPage.vue")));
    app.component("PublishPage", defineAsyncComponent(() => import("./publish/PublishPage.vue")));
    app.component("Example", Example);
    app.component("Split", Split);
    app.component("DmcaForm", DmcaForm);
  },
} satisfies Theme;
