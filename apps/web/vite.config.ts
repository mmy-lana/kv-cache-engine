import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Dev server binds 5111 and proxies /api/* to the Axum backend on 8111.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    port: 5111,
    strictPort: true,
    proxy: {
      "/api": {
        target: "http://localhost:8111",
        changeOrigin: true,
      },
    },
  },
});
