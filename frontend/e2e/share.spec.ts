import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from './fixtures';

test('share drawer resumes the selected ZIP after reload and refreshes the library after approval', async ({ library, page, request }) => {
  const api = `${library.origin}/api`;
  const collection = await request.post(`${api}/collections`, { data: { name: '分享素材' } });
  expect(collection.status()).toBe(201);
  await page.goto(library.origin);
  const trigger = page.getByRole('button', { name: '整库分享' });
  await page.getByRole('button', { name: '作者管理' }).focus();
  await page.keyboard.press('Tab');
  await expect(trigger).toBeFocused();
  await page.keyboard.press('Enter');
  const panel = page.getByRole('dialog', { name: '整库分享' });
  const exportButton = panel.getByRole('button', { name: '导出整库' });
  await expect(exportButton).toBeFocused();
  await page.keyboard.press('Enter');
  const downloadWait = page.waitForEvent('download');
  await panel.getByRole('link', { name: '下载 ZIP' }).click();
  const download = await downloadWait;
  expect(download.suggestedFilename()).toMatch(/\.zip$/i);
  const source = await readFile(await download.path());

  // Model the browser being closed before a second chunk is sent.
  const initial = await request.post(`${api}/share/imports`, { data: {
    name: '已上传一部分.zip', size: source.length, sha256: createHash('sha256').update(source).digest('hex'),
  } });
  expect(initial.status()).toBe(201);
  const { id } = await initial.json();
  const boundary = Math.floor(source.length / 2);
  const partial = await request.put(`${api}/share/imports/${id}/upload`, {
    headers: { 'Content-Range': `bytes 0-${boundary - 1}/${source.length}` }, data: source.subarray(0, boundary),
  });
  expect(partial.ok()).toBeTruthy();

  await page.reload();
  await trigger.click();
  const row = panel.getByRole('listitem').filter({ has: page.getByRole('heading', { name: '已上传一部分.zip' }) });
  await expect(row.getByRole('progressbar')).toHaveAttribute('value', String(boundary));
  const resume = async (buffer: Buffer) => {
    const chooserWait = page.waitForEvent('filechooser');
    await row.getByRole('button', { name: '继续上传' }).click();
    await (await chooserWait).setFiles({ name: '分享素材.zip', mimeType: 'application/zip', buffer });
  };
  const different = Buffer.from(source);
  different.writeUInt8(different.readUInt8(0) ^ 1, 0);
  await resume(different);
  await expect(panel.getByRole('alert')).toContainText('文件内容不同');
  await expect(row.getByRole('progressbar')).toHaveAttribute('value', String(boundary));
  await resume(source);
  await expect(row.getByRole('region', { name: '导入预览' })).toContainText('分享素材（导入）');
  await expect(row).toContainText('待确认');
  const before = await (await request.get(`${api}/navigation`)).json();
  expect(before.collections.map((item: { name: string }) => item.name)).toEqual(['分享素材']);
  const confirmed = page.waitForResponse(response => response.url().endsWith(`/share/imports/${id}/confirm`));
  await row.getByRole('button', { name: '确认导入' }).click();
  expect((await confirmed).status()).toBe(202);
  await page.keyboard.press('Escape');
  await expect(panel).toBeHidden();
  await expect(trigger).toBeFocused();
  await expect(page.getByRole('navigation', { name: '资料库导航' }).getByText('分享素材（导入）', { exact: true })).toBeVisible();

  await trigger.click();
  const choose = page.waitForEvent('filechooser');
  await panel.getByRole('button', { name: '导入 ZIP' }).click();
  await (await choose).setFiles({ name: '再试一次.zip', mimeType: 'application/zip', buffer: source });
  await expect(panel.getByRole('listitem').filter({ has: page.getByRole('heading', { name: '再试一次.zip' }) })).toContainText('原包已成功导入');
});
