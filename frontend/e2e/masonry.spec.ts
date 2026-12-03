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

  const gallery = page.getByRole('region', { name: '条目卡片' });
  await page.setViewportSize({ width: 390, height: 844 });
  await expectPacked(cards, true);
  expect(await cards.evaluateAll(nodes => nodes.map(node => node.getAttribute('aria-label')))).toEqual(titles);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  expect(Math.abs((await cards.first().boundingBox())!.width - (await gallery.boundingBox())!.width)).toBeLessThan(1);

  await page.setViewportSize({ width: 1100, height: 844 });
  await expectPacked(cards);
  await page.evaluate(() => { document.documentElement.dir = 'rtl'; });
  const first = (await cards.first().boundingBox())!;
  const track = (await gallery.boundingBox())!;
  expect(Math.abs(first.x + first.width - track.x - track.width)).toBeLessThan(1);
});

test('cards preserve repository placement, group titles tightly, and wrap authors and tags only when needed', async ({ page, request, library }) => {
  const api = `${library.origin}/api`;
  async function post(path: string, data: object | Buffer) {
    const response = await request.post(`${api}${path}`, { data, failOnStatusCode: true });
    return response.json();
  }
  const { id } = await post('/collections', { name: '卡片样本' });
  const tagName = '图形与色彩管理';
  const tag = await post(`/collections/${id}/tags`, { name: tagName, aliases: [] });
  await post('/authors', { id: 'lin_yun', name: '林云（编者）', url: '' });
  const title = '图形学资料';
  const subtitle = '渲染、颜色和材质';
  const description = '用于整理图形学资料。';
  const entry = await post(`/collections/${id}/entries`, {
    title, subtitle, card_type: 'regular', description, author_ids: ['lin_yun'], list_ids: [], tag_ids: [tag.id],
    links: ['https://github.com/meta/astryx'],
  });
  const file = await post(`/entries/${entry.id}/attachments?name=portrait.png`, portraitPng);

  await page.goto(library.origin);
  const card = page.getByRole('article', { name: title });
  const heading = card.getByRole('heading', { name: title });
  const repo = card.getByRole('link', { name: 'meta/astryx', exact: true });
  await expect(repo).toHaveCount(1);
  expect((await repo.boundingBox())!.y).toBeLessThan((await heading.boundingBox())!.y);
  const tagLabel = card.getByText(tagName, { exact: true });
  const author = card.getByText(/林云（编者）/);
  await expect(card.getByRole('list', { name: '附件和链接数量' })).toHaveCount(0);
  await expect(tagLabel).toBeVisible();
  expect(Math.abs((await tagLabel.boundingBox())!.x - (await heading.boundingBox())!.x)).toBeLessThan(1);
  await page.getByRole('button', { name: '显示常规卡片作者' }).click();
  await page.getByRole('button', { name: '显示简介' }).click();

  async function expectAttributionLayout(stacked: boolean) {
    await expect(async () => {
      const [tagBox, authorBox, titleBox, subtitleBox, descriptionBox] = await Promise.all(
        [tagLabel, author, heading, card.getByText(subtitle), card.getByText(description)].map(locator => locator.boundingBox()),
      );
      expect(Math.abs(authorBox!.x - titleBox!.x)).toBeLessThan(1);
      const groupGap = descriptionBox!.y - subtitleBox!.y - subtitleBox!.height;
      expect(groupGap).toBeGreaterThan(subtitleBox!.y - titleBox!.y - titleBox!.height);
      expect(groupGap).toBeGreaterThan(authorBox!.y - descriptionBox!.y - descriptionBox!.height);
      if (stacked) {
        expect(tagBox!.y).toBeGreaterThanOrEqual(authorBox!.y + authorBox!.height);
        expect(Math.abs(tagBox!.x - authorBox!.x)).toBeLessThan(1);
      } else {
        expect(tagBox!.x).toBeGreaterThan(authorBox!.x + authorBox!.width);
        expect(Math.abs((authorBox!.y + authorBox!.height / 2) - (tagBox!.y + tagBox!.height / 2))).toBeLessThan(1);
        expect(Math.abs(tagBox!.x + tagBox!.width - titleBox!.x - titleBox!.width)).toBeLessThan(1);
      }
    }).toPass({ timeout: 4000 });
  }
  await expectAttributionLayout(false);
  await page.setViewportSize({ width: 250, height: 844 });
  await expectAttributionLayout(true);

  await request.put(`${api}/entries/${entry.id}/cover`, { data: { attachment_id: file.id }, failOnStatusCode: true });
  await page.reload();
  const cover = card.getByRole('img', { name: '封面：portrait.png' });
  await expect(cover).toBeVisible();
  await expect(repo).toHaveCount(1);
  expect((await cover.boundingBox())!.y).toBeLessThan((await heading.boundingBox())!.y);
  expect((await repo.boundingBox())!.y).toBeGreaterThan((await heading.boundingBox())!.y);
});
