import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex } from '@noble/hashes/utils.js';

self.addEventListener('message', async ({ data: file }: MessageEvent<File>) => {
  const size = 8 * 1024 * 1024;
  try {
    const hasher = sha256.create();
    for (let offset = 0; offset < file.size; offset += size) {
      const bytes = await file.slice(offset, offset + size).arrayBuffer();
      hasher.update(new Uint8Array(bytes));
      self.postMessage({ done: offset + bytes.byteLength });
    }
    self.postMessage({ hash: bytesToHex(hasher.digest()) });
  } catch {
    self.postMessage({ error: '无法读取所选 ZIP。请重新选择文件。' });
  }
});
