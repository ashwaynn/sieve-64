import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      // changeOrigin rewrites the forwarded Host to the target (localhost:8080),
      // matching the backend's Host allowlist (its DNS-rebinding guard).
      '/analyze': {
        target: 'http://localhost:8080',
        changeOrigin: true,
      },
      '/providers': {
        target: 'http://localhost:8080',
        changeOrigin: true,
      },
    },
  },
})
