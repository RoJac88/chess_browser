/* @refresh reload */
import { render } from "solid-js/web";
import { App } from "./App";
import "./boardDefaults.css";
import "./theme.css";
import "./reset.css";
import "./ui.css";

render(() => <App />, document.getElementById("root") as HTMLElement);
