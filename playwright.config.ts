import { defineConfig } from '@playwright/test';

const baseURL = 'http://127.0.0.1:5187';

export default defineConfig({
  testDir: './e2e',
  timeout: 150000,
  use: { baseURL, viewport: { width: 980, height: 640 }, reducedMotion: 'reduce' },
  webServer: {
    timeout: 180000,
    command: 'bun run build && bunx vite preview --host 127.0.0.1 --port 5187',
    url: baseURL,
  },
});
