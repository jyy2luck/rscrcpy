import assert from "node:assert/strict";
import { nextTick } from "vue";

let change;
let stored = "system";
const classes = new Set();
const media = { matches: false, addEventListener: (event, handler) => { assert.equal(event, "change"); change = handler; } };
globalThis.window = { matchMedia: query => { assert.equal(query, "(prefers-color-scheme: dark)"); return media; } };
globalThis.document = { documentElement: { dataset: {}, classList: { toggle: (key, enabled) => enabled ? classes.add(key) : classes.delete(key) } } };
globalThis.localStorage = { getItem: () => stored, setItem: (_, value) => { stored = value; } };
const { initTheme, themeMode, darkTheme } = await import("../src/lib/theme.js");
initTheme();
const check = expected => { assert.equal(darkTheme.value, expected); assert.equal(classes.has("dark"), expected); assert.equal(document.documentElement.dataset.theme, expected ? "dark" : "light"); };
check(false);
media.matches = true; change(); check(true);
themeMode.value = "light"; await nextTick(); check(false);
media.matches = false; change(); check(false);
themeMode.value = "dark"; await nextTick(); check(true);
assert.equal(stored, "dark");
media.matches = true; change(); check(true);
themeMode.value = "system"; await nextTick(); check(true);
media.matches = false; change(); check(false);
// A denied storage write must not break a live theme change.
localStorage.setItem = () => { throw new Error("storage denied"); };
themeMode.value = "dark"; await nextTick(); check(true);
console.log("主题检查通过：系统实时切换、手动覆盖、恢复跟随、持久化、存储拒绝。");
