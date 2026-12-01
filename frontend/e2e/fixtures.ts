import { test as base } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import { once } from 'node:events';
import { access, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const executable = process.platform === 'win32' ? 'personal-database.exe' : 'personal-database';
const binary = process.env.PERSONAL_DATABASE_TEST_BIN ? resolve(process.env.PERSONAL_DATABASE_TEST_BIN) : join(root, 'target', 'debug', executable);
type LibraryServer = { origin: string; restart: () => Promise<string> };

export const test = base.extend<{ library: LibraryServer }>({
  library: async ({}, use) => {
    try { await access(binary); }
    catch { throw new Error(`Rust server not found at ${binary}; run cargo build --locked from the repository root first.`); }
    try { await access(join(root, 'frontend', 'dist', 'index.html')); }
    catch { throw new Error('Frontend production build not found; run npm run build in frontend first.'); }
    const dataDir = await mkdtemp(join(tmpdir(), 'personal-library-e2e-'));
    let processHandle: ChildProcess | undefined;
    async function start() {
      const child = spawn(binary, [], {
        cwd: root, windowsHide: true,
        env: { ...process.env, PERSONAL_DATABASE_DATA_DIR: dataDir, PERSONAL_DATABASE_ADDR: '127.0.0.1:0' },
        stdio: ['ignore', 'pipe', 'pipe'],
      });
      processHandle = child;
      let stderr = '';
      child.stderr.setEncoding('utf8');
      child.stderr.on('data', chunk => { stderr = (stderr + chunk).slice(-4000); });
      return await new Promise<string>((ready, fail) => {
        const output = createInterface({ input: child.stdout });
        const timeout = setTimeout(() => finish(undefined, new Error(`Rust server startup timed out. ${stderr}`)), 10_000);
        function finish(origin?: string, error?: Error) {
          clearTimeout(timeout);
          output.close();
          if (origin) ready(origin);
          else fail(error);
        }
        output.on('line', line => {
          const match = line.match(/http:\/\/127\.0\.0\.1:\d+/);
          if (match) finish(match[0]);
        });
        child.once('error', error => finish(undefined, error));
        child.once('exit', code => finish(undefined, new Error(`Rust server exited (${code}). ${stderr}`)));
      });
    }
    async function stop() {
      const child = processHandle;
      processHandle = undefined;
      if (!child?.pid || child.exitCode !== null || child.signalCode !== null) return;
      const exited = once(child, 'exit');
      child.kill();
      await exited;
    }
    try {
      const origin = await start();
      await use({ origin, restart: async () => { await stop(); return start(); } });
    } finally {
      try { await stop(); }
      finally { await rm(dataDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); }
    }
  },
});
export { expect } from '@playwright/test';
