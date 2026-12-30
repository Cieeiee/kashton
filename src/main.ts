import { usePreferredDark } from "@vueuse/core";
import { createApp, watchEffect } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import { router } from "@/router";
import "@/assets/main.css";

const dark = usePreferredDark();
watchEffect(() => { document.documentElement.classList.toggle("dark", dark.value); });

const app = createApp(App);
app.use(createPinia());
app.use(router);
app.mount("#app");
