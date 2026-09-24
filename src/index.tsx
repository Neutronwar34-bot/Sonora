/* @refresh reload */
import { render } from "solid-js/web";
import App from "./App";
import { setLanguage, storedLanguagePref } from "./i18n";
import { applyTheme, initialThemeId } from "./themes/registry";
import "./styles/base.css";

const root = document.getElementById("root");
if (root) {
  // The window stays hidden until `app_ready`, so waiting for theme CSS and
  // translations here is flash-free.
  await Promise.all([applyTheme(initialThemeId()), setLanguage(storedLanguagePref())]);
  render(() => <App />, root);
}
