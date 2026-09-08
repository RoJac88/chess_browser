/* @refresh reload */
import { render } from "solid-js/web";
import { App } from "./App";
import { initExternalDropBridge } from "./lib/externalDrop";
import "./boardDefaults.css";
import "./theme.css";
import "./reset.css";
import "./ui.css";

window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());
initExternalDropBridge();

render(() => <App />, document.getElementById("root") as HTMLElement);
