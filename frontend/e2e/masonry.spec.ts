import type { Locator } from '@playwright/test';
import { expect, test } from './fixtures';

const portraitPng = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAACCAAAAAC86un7AAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC', 'base64');

// Check the visible edges, independently of how the gallery chooses its columns.
async function expectPacked(cards: Locator, single = false) {
  await expect(async () => {
    const boxes = await Promise.all((await cards.all()).map(async card => (await card.boundingBox())!));
    const bottoms = new Map<number, number>();
    const gaps: number[] = [];
    for (const [i, box] of boxes.entries()) {
      const x = Math.round(box.x);
      const bottom = bottoms.get(x);
      if (bottom !== undefined) gaps.push(box.y - bottom);
      else expect(Math.abs(box.y - boxes[0]!.y)).toBeLessThan(1);
      bottoms.set(x, box.y + box.height);
      const previous = boxes[i - 1];
      if (previous) {
        expect(box.y).toBeGreaterThanOrEqual(previous.y - 0.02);
        if (Math.abs(box.y - previous.y) < 0.01) expect(x).toBeGreaterThan(previous.x);
      }
    }
    if (single) expect(bottoms.size).toBe(1);
    else expect(bottoms.size).toBeGreaterThan(1);
    expect(gaps.length).toBeGreaterThan(1);
    expect(Math.min(...gaps)).toBeGreaterThan(0);
    expect(Math.max(...gaps)).toBeLessThanOrEqual(20);
    expect(Math.max(...gaps) - Math.min(...gaps)).toBeLessThan(1);
  }).toPass({ timeout: 4000 });
}

test('short columns stay packed across a late portrait, filtering and viewport changes', async ({ page, request, library }) => {
  const api = `${library.origin}/api`;
  const collection = await request.post(`${api}/collections`, { data: { name: '排版样本' }, failOnStatusCode: true });
  const { id } = await collection.json();
  const titles = Array.from({ length: 12 }, (_, i) => `${i % 2 ? '摘录' : '选集'} ${i + 1}`);
  let preview = '';
  for (const [i, title] of titles.entries()) {
    const entry = await request.post(`${api}/collections/${id}/entries`, { failOnStatusCode: true, data: {
      title, card_type: i === 0 ? 'illustration' : 'regular', description: '全文保留。'.repeat(i % 3 === 1 ? 64 : 1),
      author_ids: [], links: [], list_ids: [], tag_ids: [],
    } });
    if (i === 0) {
      const path = `${api}/entries/${(await entry.json()).id}`;
      // A 1 × 2 PNG; the illustration grows to twice its rendered width after decode.
      const file = await request.post(`${path}/attachments?name=portrait.png`, { data: portraitPng, failOnStatusCode: true });
      const attachment = (await file.json()).id;
      await request.put(`${path}/cover`, { data: { attachment_id: attachment }, failOnStatusCode: true });
      preview = `${api}/attachments/${attachment}/preview`;
    }
  }

  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  await page.route(preview, async route => { await gate; await route.continue(); });
  const cards = page.getByRole('region', { name: '条目卡片' }).getByRole('article');
  const image = cards.first().getByRole('img', { name: '封面：portrait.png', exact: true });
  const firstTitle = cards.first().getByRole('button', { name: titles[0], exact: true });
  let initialHeight: number;
  try {
    await page.goto(library.origin, { waitUntil: 'domcontentloaded' });
    await expect(cards).toHaveCount(titles.length);
    await expectPacked(cards);
    expect(await image.evaluate(el => (el as HTMLImageElement).naturalHeight)).toBe(0);
    await firstTitle.focus();
    initialHeight = (await cards.first().boundingBox())!.height;
  } finally { release(); }
  await expect.poll(async () => (await cards.first().boundingBox())!.height).toBeGreaterThan(initialHeight + 200);
  await expectPacked(cards);

  await expect(firstTitle).toBeFocused();
  const search = page.getByRole('searchbox', { name: '搜索条目' });
  await search.fill('选集');
  await search.press('Enter');
  await expect(cards).toHaveCount(titles.length / 2);
  await expectPacked(cards);
  await search.fill('');
  await search.press('Enter');
  await expect(cards).toHaveCount(titles.length);

  await page.setViewportSize({ width: 390, height: 844 });
  await expectPacked(cards, true);
  expect(await cards.evaluateAll(nodes => nodes.map(node => node.getAttribute('aria-label')))).toEqual(titles);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.setViewportSize({ width: 1100, height: 844 });
  await expectPacked(cards);
});

test('a coverless regular card starts with its repository and wraps counts only when needed', async ({ page, request, library }) => {
  const api = `${library.origin}/api`;
  async function post(path: string, data: object | Buffer) {
    const response = await request.post(`${api}${path}`, { data, failOnStatusCode: true });
    return response.json();
  }
  const { id } = await post('/collections', { name: '卡片样本' });
  const tagName = '图形渲染与色彩管理学习笔记';
  const tag = await post(`/collections/${id}/tags`, { name: tagName, aliases: [] });
  await post('/authors', { id: 'lin_yun', name: '林云', url: '' });
  const title = '图形学资料';
  const entry = await post(`/collections/${id}/entries`, {
    title, card_type: 'regular', description: '', author_ids: ['lin_yun'], list_ids: [], tag_ids: [tag.id],
    links: ['https://github.com/meta/astryx'],
  });
  const file = await post(`/entries/${entry.id}/attachments?name=portrait.png`, portraitPng);

  await page.goto(library.origin);
  const card = page.getByRole('article', { name: title });
  const heading = card.getByRole('heading', { name: title });
  const repo = card.getByRole('link', { name: 'meta/astryx', exact: true });
  await expect(repo).toHaveCount(1);
  expect((await repo.boundingBox())!.y).toBeLessThan((await heading.boundingBox())!.y);
  await expect(card.getByText('林云')).toBeVisible();
  const tagLabel = card.getByText(tagName, { exact: true });
  const counts = card.getByRole('list', { name: '附件和链接数量' });
  await expect(counts.getByRole('listitem')).toHaveText(['附件：1', '链接：1']);

  async function expectCountLayout(stacked: boolean) {
    await expect(async () => {
      const [tagBox, countBox, titleBox] = await Promise.all([tagLabel.boundingBox(), counts.boundingBox(), heading.boundingBox()]);
      if (stacked) {
        expect(countBox!.y).toBeGreaterThanOrEqual(tagBox!.y + tagBox!.height);
        expect(Math.abs(countBox!.x - tagBox!.x)).toBeLessThan(1);
      } else {
        expect(countBox!.x).toBeGreaterThan(tagBox!.x + tagBox!.width);
        expect(Math.abs(countBox!.y + countBox!.height / 2 - tagBox!.y - tagBox!.height / 2)).toBeLessThan(1);
        expect(Math.abs(countBox!.x + countBox!.width - titleBox!.x - titleBox!.width)).toBeLessThan(1);
      }
    }).toPass({ timeout: 4000 });
  }
  await expectCountLayout(false);
  await page.setViewportSize({ width: 250, height: 844 });
  await expectCountLayout(true);

  await request.put(`${api}/entries/${entry.id}/cover`, { data: { attachment_id: file.id }, failOnStatusCode: true });
  await page.reload();
  const cover = card.getByRole('img', { name: '封面：portrait.png' });
  await expect(cover).toBeVisible();
  await expect(repo).toHaveCount(1);
  expect((await cover.boundingBox())!.y).toBeLessThan((await heading.boundingBox())!.y);
  expect((await repo.boundingBox())!.y).toBeGreaterThan((await heading.boundingBox())!.y);
});
