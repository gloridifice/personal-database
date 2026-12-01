import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  timeout: 75_000,
  expect: { timeout: 8_000 },
  use: {
    ...devices['Desktop Chrome'],
    channel: process.env.PERSONAL_DATABASE_TEST_BROWSER || undefined,
    viewport: { width: 1400, height: 930 },
    reducedMotion: 'reduce',
    trace: 'retain-on-failure',
  },
});
