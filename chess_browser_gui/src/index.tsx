/* @refresh reload */
// Global CSS first: component stylesheets (imported through App) must come
// later in the cascade so a component's own rules override the shared
// primitives at equal specificity.
import "./boardDefaults.css";
import "./theme.css";
import "./reset.css";
import "./ui.css";
import { render } from "solid-js/web";
import { App } from "./App";
import { initExternalDropBridge } from "./lib/externalDrop";

window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());
initExternalDropBridge();

render(() => <App />, document.getElementById("root") as HTMLElement);
