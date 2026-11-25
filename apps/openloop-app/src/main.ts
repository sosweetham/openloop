import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import { appearance } from "./lib/theme.svelte";

appearance.apply();

export default mount(App, { target: document.getElementById("app")! });
