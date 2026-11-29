import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The page and the Agents server share one origin through this proxy, as they will when deployed.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { proxy: { "/agents-api": { target: process.env.AGENTS_URL ?? "http://127.0.0.1:8000", rewrite: (p) => p.replace(/^\/agents-api/, "") } } },
});
