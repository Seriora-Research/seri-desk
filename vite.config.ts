import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  build: {
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            {
              name: "react-vendor",
              test: /[\\/]node_modules[\\/](react|react-dom|scheduler|zustand)[\\/]/,
              priority: 20,
            },
            {
              name: "markdown-vendor",
              test: /[\\/]node_modules[\\/](react-markdown|remark-.*|rehype-.*|unified|mdast-.*|micromark.*|hast-.*|unist-.*|vfile.*|property-information|comma-separated-tokens|space-separated-tokens|decode-named-character-reference|character-entities.*)[\\/]/,
              priority: 15,
            },
            {
              name: "tauri-vendor",
              test: /[\\/]node_modules[\\/]@tauri-apps[\\/]/,
              priority: 15,
            },
            {
              name: "xterm-vendor",
              test: /[\\/]node_modules[\\/]@xterm[\\/]/,
              priority: 15,
            },
            {
              name: "icons-vendor",
              test: /[\\/]node_modules[\\/]lucide-react[\\/]/,
              priority: 10,
            },
          ],
        },
      },
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
  },
});
