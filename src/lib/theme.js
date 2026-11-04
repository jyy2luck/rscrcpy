import { ref, watch } from "vue";

export const themeMode = ref("system");
export const darkTheme = ref(false);

export function initTheme() {
  const media = window.matchMedia("(prefers-color-scheme: dark)");
  try {
    const saved = localStorage.getItem("rscrcpy-theme");
    if (["system", "light", "dark"].includes(saved)) themeMode.value = saved;
  } catch { /* System theme also works when storage is unavailable. */ }
  const apply = () => {
    darkTheme.value = themeMode.value === "dark" || themeMode.value === "system" && media.matches;
    document.documentElement.classList.toggle("dark", darkTheme.value);
    document.documentElement.dataset.theme = darkTheme.value ? "dark" : "light";
  };
  apply();
  media.addEventListener("change", apply);
  watch(themeMode, () => {
    try { localStorage.setItem("rscrcpy-theme", themeMode.value); } catch { /* Keep the current selection for this session. */ }
    apply();
  });
}
