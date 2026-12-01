import { defineConfig } from 'vite';

const target = `http://${process.env.PERSONAL_DATABASE_ADDR || '127.0.0.1:4318'}`;

export default defineConfig({
  server: { proxy: { '/api': { target } } },
});
