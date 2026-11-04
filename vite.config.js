import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  optimizeDeps: { entries: ["index.html"] },
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1535,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/escrcpy/**"] },
  },
  build: { target: ["es2022", "safari15"] },
});
