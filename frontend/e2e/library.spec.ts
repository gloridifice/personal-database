import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { Locator, Page } from '@playwright/test';
import { expect, test } from './fixtures';

const dialog = (page: Page) => page.getByRole('dialog');
const button = (target: Page | Locator, name: string) => target.getByRole('button', { name, exact: true });
const card = (page: Page, title: string) => page.getByRole('article', { name: title, exact: true });
const group = (page: Page, name: string) => page.getByRole('navigation').getByRole('region', { name, exact: true });

async function collectionAction(page: Page, name: string, action: '编辑合集' | '标签管理' | '新建列表') {
  const row = group(page, name);
  await row.getByText(name, { exact: true }).hover();
  await button(row, `${action}：${name}`).click();
}

async function nameRecord(page: Page, action: string, field: string, name: string) {
  await button(page, action).first().click();
  await saveName(page, field, name);
}
async function saveName(page: Page, field: string, name: string) {
  await dialog(page).getByLabel(field, { exact: true }).fill(name);
  await button(dialog(page), '保存').click();
  await expect(dialog(page)).toHaveCount(0);
}
async function dismiss(page: Page) {
  await button(dialog(page), '关闭面板').click();
  await expect(dialog(page)).toHaveCount(0);
}
async function addTag(page: Page, collection: string, name: string, alias?: string) {
  await collectionAction(page, collection, '标签管理');
  await button(dialog(page), '新建标签').click();
  await dialog(page).getByLabel('标签名称').fill(name);
  if (alias) {
    await button(dialog(page), '添加别名').click();
    await dialog(page).getByLabel('语言 1').fill('zh-CN');
    await dialog(page).getByLabel('别名 1', { exact: true }).fill(alias);
  }
  await button(dialog(page), '保存').click();
  await expect(dialog(page).getByRole('button', { name: `编辑标签 ${name}`, exact: true })).toBeVisible();
  await dismiss(page);
}
async function beginEntry(page: Page, title: string) {
  await button(page, '新建条目').click();
  await dialog(page).getByLabel('主标题', { exact: true }).fill(title);
}
async function saveEntry(page: Page, title: string) {
  await button(dialog(page), '保存条目').click();
  await expect(dialog(page)).toHaveAccessibleName(title);
}
async function editEntry(page: Page, title: string) {
  await button(card(page, title), title).click();
  await button(dialog(page), '编辑条目').click();
  await expect(dialog(page)).toHaveAccessibleName('编辑条目');
}
async function search(page: Page, query: string) {
  await page.getByRole('searchbox', { name: '搜索条目' }).fill(query);
  await page.getByRole('searchbox', { name: '搜索条目' }).press('Enter');
}

// Contract owners: the live browser/API boundary, not duplicated storage assertions.
// Guards against a split author store, unscoped alias/list UI, and losing entries on list deletion.
test('organizations, scoped aliases, global authors and GitHub status from the real server', async ({ page, library }) => {
  await page.goto(library.origin);
  await expect(page.getByText('从第一个合集开始')).toBeVisible();
  await nameRecord(page, '新建合集', '合集名称', '研究资料');
  await collectionAction(page, '研究资料', '新建列表');
  await saveName(page, '列表名称', '待读');
  await collectionAction(page, '研究资料', '新建列表');
  await saveName(page, '列表名称', '参考');
  await nameRecord(page, '编辑列表', '列表名称', '日后参考');
  await collectionAction(page, '研究资料', '编辑合集');
  await saveName(page, '合集名称', '研究与笔记');
  await expect(button(group(page, '研究与笔记'), '日后参考')).toHaveAttribute('aria-current', 'page');
  await addTag(page, '研究与笔记', 'graphics', '图形学');

  await button(page, '作者管理').click();
  await button(dialog(page), '新建作者').click();
  await dialog(page).getByLabel('作者 ID').fill('lin_yun');
  await dialog(page).getByLabel('显示名称').fill('林云');
  await dialog(page).getByLabel('个人链接（可选）').fill('https://example.org/lin');
  await button(dialog(page), '保存').click();
  await expect(button(dialog(page), '编辑作者 林云')).toBeVisible();
  // A duplicate write must present the server's failure in the open form.
  await button(dialog(page), '新建作者').click();
  await dialog(page).getByLabel('作者 ID').fill('lin_yun');
  await dialog(page).getByLabel('显示名称').fill('另一位作者');
  const conflict = page.waitForResponse(response => response.url().endsWith('/api/authors') && response.request().method() === 'POST');
  await button(dialog(page), '保存').click();
  expect((await conflict).status()).toBe(409);
  await expect(dialog(page).getByRole('alert')).toBeVisible();
  await button(dialog(page), '返回').click();
  await dismiss(page);

  await beginEntry(page, '实时渲染导论');
  await dialog(page).getByRole('checkbox', { name: '待读', exact: true }).check();
  await expect(dialog(page).getByRole('checkbox', { name: '日后参考' })).toBeChecked();
  await dialog(page).getByRole('checkbox', { name: 'graphics', exact: true }).check();
  await dialog(page).getByRole('checkbox', { name: '林云', exact: true }).check();
  for (const [i, link] of ['https://github.com/meta/astryx', 'https://github.com/meta/astryx/blob/main/README.md', 'https://example.org/render'].entries()) {
    await button(dialog(page), '添加链接').click();
    await dialog(page).getByLabel(`链接 ${i + 1}`, { exact: true }).fill(link);
  }
  await saveEntry(page, '实时渲染导论');
  await expect(dialog(page).getByRole('link', { name: 'meta/astryx', exact: true })).toHaveCount(1);
  await expect(dialog(page).getByText(/获取中|已更新|缓存数据|暂不可用/)).toBeVisible();
  await expect(dialog(page).getByRole('link', { name: 'https://example.org/render' })).toBeVisible();
  await dismiss(page);

  await button(group(page, '研究与笔记'), '待读').click();
  await search(page, '图形学');
  await expect(card(page, '实时渲染导论')).toBeVisible();
  await search(page, 'graphics');
  await expect(card(page, '实时渲染导论')).toBeVisible();
  await nameRecord(page, '新建合集', '合集名称', '绘图归档');
  await collectionAction(page, '绘图归档', '新建列表');
  await saveName(page, '列表名称', '仅在绘图归档');
  await addTag(page, '绘图归档', 'graphics', '渲染');
  await beginEntry(page, '画布收集');
  await expect(dialog(page).getByRole('checkbox', { name: '待读', exact: true })).toHaveCount(0);
  await expect(dialog(page).getByRole('checkbox', { name: 'graphics', exact: true })).toHaveCount(1);
  await dialog(page).getByRole('checkbox', { name: 'graphics', exact: true }).check();
  await dialog(page).getByRole('checkbox', { name: '林云', exact: true }).check();
  await saveEntry(page, '画布收集');
  await dismiss(page);
  await search(page, '图形学');
  await expect(page.getByText('没有匹配的条目')).toBeVisible();
  await search(page, '渲染');
  await expect(card(page, '画布收集')).toBeVisible();

  // A collapsed, non-current collection can be managed without changing the filtered list.
  const otherGroup = button(group(page, '研究与笔记'), '研究与笔记');
  const otherTitle = otherGroup.getByText('研究与笔记', { exact: true });
  await otherTitle.click();
  await collectionAction(page, '研究与笔记', '标签管理');
  await expect(dialog(page).getByText('zh-CN · 图形学', { exact: true })).toBeVisible();
  await expect(dialog(page).getByText('zh-CN · 渲染', { exact: true })).toHaveCount(0);
  await dismiss(page);
  await collectionAction(page, '研究与笔记', '编辑合集');
  await expect(dialog(page).getByLabel('合集名称')).toHaveValue('研究与笔记');
  await dismiss(page);
  await expect(otherGroup).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('仅在绘图归档');
  await expect(page.getByRole('searchbox')).toHaveValue('渲染');
  await otherTitle.click();

  await button(page, '作者管理').click();
  await button(dialog(page), '编辑作者 林云').click();
  await expect(dialog(page).getByLabel('作者 ID')).toHaveValue('lin_yun');
  await expect(dialog(page).getByLabel('作者 ID')).not.toBeEditable();
  await dialog(page).getByLabel('显示名称').fill('林云（新版）');
  await button(dialog(page), '保存').click();
  await expect(button(dialog(page), '编辑作者 林云（新版）')).toBeVisible();
  await dismiss(page);
  await button(page, '显示常规卡片作者').click();
  await expect(card(page, '画布收集').getByText('林云（新版）')).toBeVisible();

  await button(group(page, '研究与笔记'), '待读').click();
  await expect(card(page, '实时渲染导论').getByText('林云（新版）')).toBeVisible();
  await button(page, '编辑列表').click();
  await button(dialog(page), '移入回收站').click();
  await button(dialog(page), '确认移入回收站').click();
  await expect(button(group(page, '研究与笔记'), '待读')).toHaveCount(0);
  await button(group(page, '研究与笔记'), '日后参考').click();
  await editEntry(page, '实时渲染导论');
  await expect(dialog(page).getByRole('checkbox', { name: '仅在绘图归档' })).toHaveCount(0);
  await dialog(page).getByRole('checkbox', { name: '日后参考' }).uncheck();
  await saveEntry(page, '实时渲染导论');
  await dismiss(page);
  await expect(page.getByText('这个列表还没有条目')).toBeVisible();
  await button(group(page, '研究与笔记'), '全部条目').click();
  await expect(card(page, '实时渲染导论')).toBeVisible();

  await collectionAction(page, '绘图归档', '编辑合集');
  await button(dialog(page), '移入回收站').click();
  await button(dialog(page), '取消').click();
  await expect(dialog(page)).toHaveAccessibleName('编辑合集');
  await button(dialog(page), '移入回收站').click();
  await button(dialog(page), '确认移入回收站').click();
  await expect(group(page, '绘图归档')).toHaveCount(0);
  await expect(button(group(page, '研究与笔记'), '全部条目')).toHaveAttribute('aria-current', 'page');
  await expect(card(page, '实时渲染导论')).toBeVisible();
});

test('sidebar list actions target their row without navigating until a new list is saved', async ({ page, request, library }) => {
  const api = `${library.origin}/api`;
  for (const [collection, list] of [['当前合集', '当前列表'], ['另一合集', '待编辑列表']]) {
    const result = await request.post(`${api}/collections`, { data: { name: collection }, failOnStatusCode: true });
    const { id } = await result.json();
    await request.post(`${api}/collections/${id}/lists`, { data: { name: list }, failOnStatusCode: true });
  }
  await page.goto(library.origin);
  await button(group(page, '当前合集'), '当前列表').click();
  await search(page, '保留搜索');
  const main = page.getByRole('main');
  const currentTitle = main.getByRole('heading', { level: 1 });
  await expect(button(main, '新建列表')).toHaveCount(0);
  await expect(button(main, '编辑列表')).toBeVisible();
  const other = group(page, '另一合集');
  const edit = button(other, '编辑列表：待编辑列表');
  const editVisible = () => edit.evaluate(el => el.checkVisibility({ checkOpacity: true }));
  await expect.poll(editVisible).toBe(false);
  await button(other, '待编辑列表').hover();
  await expect.poll(editVisible).toBe(true);
  await edit.click();
  await expect(dialog(page).getByLabel('列表名称')).toHaveValue('待编辑列表');
  await saveName(page, '列表名称', '已改名列表');
  await expect(button(other, '已改名列表')).toBeVisible();
  await expect(currentTitle).toHaveText('当前列表');
  await expect(page.getByRole('searchbox')).toHaveValue('保留搜索');

  const disclosure = button(other, '另一合集');
  await disclosure.getByText('另一合集', { exact: true }).click();
  await collectionAction(page, '另一合集', '新建列表');
  await dismiss(page);
  await expect(disclosure).toHaveAttribute('aria-expanded', 'false');
  await expect(currentTitle).toHaveText('当前列表');
  await expect(page.getByRole('searchbox')).toHaveValue('保留搜索');
  await collectionAction(page, '另一合集', '新建列表');
  await saveName(page, '列表名称', '新建的列表');
  await expect(currentTitle).toHaveText('新建的列表');
  await expect(button(other, '新建的列表')).toHaveAttribute('aria-current', 'page');
  await expect(button(other, '编辑列表：全部条目')).toHaveCount(0);
});

test('recycle bin separates restore from explicit permanent deletion and returns focus', async ({ page, library }) => {
  await page.goto(library.origin);
  await nameRecord(page, '新建合集', '合集名称', '回收测试');
  await beginEntry(page, '归档笔记');
  await saveEntry(page, '归档笔记');
  await button(dialog(page), '移入回收站').click();
  await button(dialog(page), '确认移入回收站').click();
  await button(page, '查看回收站').click();
  const heading = page.getByRole('heading', { name: '回收站', exact: true });
  await expect(button(page, '回收站')).toHaveAttribute('aria-current', 'page');
  const search = page.getByRole('searchbox', { name: '搜索回收站' });
  await page.keyboard.press('Control+k');
  await expect(search).toBeFocused();
  await search.fill('不匹配');
  await expect(page.getByText('没有匹配的项目')).toBeVisible();
  await button(page, '清空搜索').click();
  await expect(search).toBeFocused();
  const purge = button(page, '永久删除 归档笔记');
  await purge.click();
  const confirm = page.getByRole('alertdialog');
  await expect(button(confirm, '取消')).toBeFocused();
  await expect(confirm.getByText('将永久删除此条目及其 0 个附件。')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(confirm).toHaveCount(0);
  await expect(purge).toBeFocused();
  await button(page, '恢复 归档笔记').click();
  await expect(heading).toBeFocused();
  await expect(page.getByText('回收站为空')).toBeVisible();
  await button(page, '返回资料库').click();
  await button(card(page, '归档笔记'), '归档笔记').click();
  await button(dialog(page), '移入回收站').click();
  await button(dialog(page), '确认移入回收站').click();
  await button(page, '回收站').click();
  await purge.click();
  await button(confirm, '永久删除').click();
  await expect(page.getByText('已永久删除「归档笔记」。')).toBeVisible();
  await expect(heading).toBeFocused();
  await expect(page.getByText('回收站为空')).toBeVisible();
});

test('an optional subtitle has its own smaller line and can be found, edited and cleared', async ({ page, library }) => {
  const title = 'math v0.1.0';
  const subtitle = '图形与模拟数学库';
  const field = () => dialog(page).getByLabel('副标题（可选）');
  await page.goto(library.origin);
  await nameRecord(page, '新建合集', '合集名称', '标题样本');
  await beginEntry(page, title);
  await field().fill(subtitle);
  await saveEntry(page, title);
  await expect(dialog(page).getByText(subtitle, { exact: true })).toBeVisible();
  await dismiss(page);

  await search(page, `${title} - ${subtitle}`);
  const item = card(page, title);
  const caption = item.getByText(subtitle, { exact: true });
  const heading = item.getByRole('heading', { name: title, exact: true });
  await expect(caption).toBeVisible();
  await expect(button(item, title)).toHaveAccessibleDescription(subtitle);
  const main = (await heading.boundingBox())!;
  const sub = (await caption.boundingBox())!;
  expect(sub.y).toBeGreaterThanOrEqual(main.y + main.height);
  const fontSize = (node: Locator) => node.evaluate(el => parseFloat(getComputedStyle(el).fontSize));
  expect(await fontSize(caption)).toBeLessThan(await fontSize(button(item, title)));
  await expect(caption).toHaveCSS('font-weight', '400');

  await search(page, '模拟数学');
  await editEntry(page, title);
  await expect(field()).toHaveValue(subtitle);
  await field().fill('');
  await saveEntry(page, title);
  await expect(dialog(page).getByText(subtitle, { exact: true })).toHaveCount(0);
  await dismiss(page);
  await expect(page.getByText('没有匹配的条目')).toBeVisible();
  await search(page, '');
  await expect(item).toBeVisible();
  await expect(caption).toHaveCount(0);
});

const coverPng = async (page: Page, width: number, height: number) => Buffer.from(await page.evaluate(({ width, height }) => {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d')!;
  ctx.fillStyle = '#404040'; ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = '#d4d4d4'; ctx.fillRect(0, 0, width, height / 5); ctx.fillRect(0, height * 4 / 5, width, height / 5);
  return canvas.toDataURL('image/png').split(',')[1]!;
}, { width, height }), 'base64');

function wave() {
  const file = Buffer.alloc(44 + 2400, 128);
  file.fill(0, 0, 44);
  file.write('RIFF', 0); file.writeUInt32LE(file.length - 8, 4);
  file.write('WAVEfmt ', 8); file.writeUInt32LE(16, 16);
  file.writeUInt16LE(1, 20); file.writeUInt16LE(1, 22);
  file.writeUInt32LE(8000, 24); file.writeUInt32LE(8000, 28);
  file.writeUInt16LE(1, 32); file.writeUInt16LE(8, 34);
  file.write('data', 36); file.writeUInt32LE(file.length - 44, 40);
  return file;
}

test('the author toggle changes only regular cards and resets on reload', async ({ page, request, library }) => {
  async function post(path: string, data: object) {
    const response = await request.post(`${library.origin}/api${path}`, { data, failOnStatusCode: true });
    return response.json();
  }
  const { id } = await post('/collections', { name: '卡片展示' });
  const { id: listId } = await post(`/collections/${id}/lists`, { name: '作者样本' });
  await post('/authors', { id: 'lin_yun', name: '林云', url: '' });
  for (const [title, card_type] of [['常规摘录', 'regular'], ['插画摘录', 'illustration']]) {
    await post(`/collections/${id}/entries`, {
      title, card_type, description: '样例简介。', author_ids: ['lin_yun'], list_ids: [listId], tag_ids: [], links: [],
    });
  }

  await page.goto(library.origin);
  const regular = card(page, '常规摘录');
  const regularAuthor = regular.getByText('林云');
  const artAuthor = card(page, '插画摘录').getByText('林云');
  const tools = page.getByRole('complementary', { name: '列表视图工具' });
  const toggle = button(tools, '显示常规卡片作者');
  await expect(regular).toBeVisible();
  await expect(artAuthor).toBeVisible();
  await expect(regularAuthor).toBeHidden();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await button(regular, '常规摘录').click();
  await expect(dialog(page).getByText('林云', { exact: true })).toBeVisible();
  await dismiss(page);

  await toggle.focus();
  await toggle.press('Space');
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(regularAuthor).toBeVisible();
  await expect(artAuthor).toBeVisible();
  await expect(button(tools, '显示简介')).toHaveAttribute('aria-pressed', 'false');
  await button(group(page, '卡片展示'), '作者样本').click();
  await search(page, '摘录');
  await expect(page.getByRole('heading', { name: '搜索结果' })).toBeVisible();
  await expect(regularAuthor).toBeVisible();

  await toggle.click();
  await expect(regularAuthor).toBeHidden();
  await expect(artAuthor).toBeVisible();
  await toggle.click();
  await expect(regularAuthor).toBeVisible();
  await page.reload();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(regular).toBeVisible();
  await expect(regularAuthor).toBeHidden();
  await expect(artAuthor).toBeVisible();
});

test('detail navigation stays in the filtered list with stationary desktop and narrow controls', async ({ page, request, library }) => {
  async function post(path: string, data: object | Buffer) {
    const response = await request.post(`${library.origin}/api${path}`, { data, failOnStatusCode: true });
    return response.json();
  }
  const { id } = await post('/collections', { name: '封面浏览' });
  const { id: listId } = await post(`/collections/${id}/lists`, { name: '选集' });
  async function add(title: string, lists: number[], cover?: { name: string; width: number; height: number }) {
    const entry = await post(`/collections/${id}/entries`, {
      title, card_type: cover && cover.height > cover.width ? 'illustration' : 'regular',
      description: '独立滚动的详情。\n'.repeat(70), list_ids: lists, author_ids: [], tag_ids: [], links: [],
    });
    if (cover) {
      const png = await coverPng(page, cover.width, cover.height);
      const file = await post(`/entries/${entry.id}/attachments?name=${cover.name}`, png);
      await request.put(`${library.origin}/api/entries/${entry.id}/cover`, { data: { attachment_id: file.id }, failOnStatusCode: true });
    }
  }
  await add('样本竖图', [listId], { name: 'tall.png', width: 400, height: 1600 });
  await add('不匹配搜索', [listId]);
  await add('样本不在列表', []);
  await add('样本无封面', [listId]);
  await add('样本横图', [listId], { name: 'wide.png', width: 1600, height: 400 });
  await page.goto(library.origin);
  await button(group(page, '封面浏览'), '选集').click();
  await search(page, '样本');
  await expect(page.getByRole('heading', { name: '搜索结果' })).toBeVisible();
  await expect(card(page, '不匹配搜索')).toHaveCount(0);
  const trigger = button(card(page, '样本竖图'), '样本竖图');
  await trigger.click();
  const detail = dialog(page);
  const previous = button(detail, '上一条');
  const next = button(detail, '下一条');
  const positions = () => Promise.all([previous.boundingBox(), next.boundingBox()]);
  const lastAction = button(detail, '移入回收站');
  const heading = (title: string) => detail.getByRole('heading', { name: title, exact: true });
  const tall = detail.getByRole('img', { name: '封面：tall.png' });
  const wide = detail.getByRole('img', { name: '封面：wide.png' });
  await expect(tall).toBeVisible();
  const fixed = await positions();
  const tallBox = (await tall.boundingBox())!;
  const viewport = page.viewportSize()!;
  expect(tallBox.height).toBeLessThanOrEqual(viewport.height);
  expect(Math.abs(tallBox.width / tallBox.height - .25)).toBeLessThan(.01);
  expect(tallBox.x + tallBox.width).toBeLessThan((await heading('样本竖图').boundingBox())!.x);
  await expect(previous).toBeDisabled();
  await tall.click();
  await expect(detail).toHaveAccessibleName('样本竖图');
  await lastAction.scrollIntoViewIfNeeded();
  expect(await positions()).toEqual(fixed);

  // Reuse the same pointer coordinates even when no cover is shown.
  const [left, right] = fixed;
  const clickCenter = (box: NonNullable<typeof right>) => page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await clickCenter(right!);
  await expect(detail).toHaveAccessibleName('样本无封面');
  await expect(detail.getByText('未设置封面')).toBeVisible();
  expect(await positions()).toEqual(fixed);
  await clickCenter(right!);
  await expect(detail).toHaveAccessibleName('样本横图');
  await expect(wide).toBeVisible();
  expect(await positions()).toEqual(fixed);
  await expect(next).toBeDisabled();
  await clickCenter(right!);
  await expect(detail).toHaveAccessibleName('样本横图');
  await clickCenter(left!);
  await expect(detail).toHaveAccessibleName('样本无封面');

  await page.setViewportSize({ width: 390, height: 844 });
  const narrow = await positions();
  await previous.press('Enter');
  await expect(tall).toBeVisible();
  const stackedCover = (await tall.boundingBox())!;
  expect(stackedCover.y + stackedCover.height).toBeLessThan((await heading('样本竖图').boundingBox())!.y);
  await lastAction.scrollIntoViewIfNeeded();
  expect(await positions()).toEqual(narrow);
  await page.keyboard.press('Escape');
  await expect(detail).toHaveCount(0);

  await page.setViewportSize(viewport);
  await trigger.scrollIntoViewIfNeeded();
  const scrollY = await page.evaluate(() => window.scrollY);
  expect(scrollY).toBeGreaterThan(0);
  await trigger.click();
  await expect(tall).toBeVisible();
  await page.mouse.click(8, 20);
  await expect(detail).toHaveCount(0);
  await expect(trigger).toBeFocused();
  await expect(page.getByRole('searchbox')).toHaveValue('样本');
  expect(await page.evaluate(() => window.scrollY)).toBe(scrollY);
});

// An end-to-end assertion on computed browser geometry and the observable wire;
// it fails even if metadata is correct but a viewer mounts early or CSS stretches/crops a card.
test('fixed card widths, portrait covers, lazy preview and original downloads survive restart', async ({ page, library }) => {
  const attachmentsSeen: string[] = [];
  page.on('request', request => {
    const path = new URL(request.url()).pathname;
    if (request.method() === 'GET' && /^\/api\/attachments\/\d+\/(preview|download)$/.test(path)) attachmentsSeen.push(path);
  });
  await page.goto(library.origin);
  await nameRecord(page, '新建合集', '合集名称', '媒体实验');
  await collectionAction(page, '媒体实验', '新建列表');
  await saveName(page, '列表名称', '两种卡片');
  const png = await coverPng(page, 120, 300);
  const long = '保留完整的底部信息。'.repeat(13) + '这句在简介最后一行，不应被截断。';
  const note = '从 SQLite 留存的文本\n<iframe>只是普通字节</iframe>';
  const unknowns = ['原始数据.bin', '样例.docx', '工程.psd'];
  const bytes = Buffer.from([0, 255, 1, 61, 47, 34, 0, 128]);
  const image = { name: '竖图.png', mimeType: 'image/png', buffer: png };

  await beginEntry(page, '常规长条目');
  await dialog(page).getByLabel('简介（可选）').fill(long);
  await dialog(page).getByLabel('选择附件文件').setInputFiles([
    image, { name: '说明.txt', mimeType: 'text/plain', buffer: Buffer.from(note) },
    { name: '试听.wav', mimeType: 'audio/wav', buffer: wave() },
    ...unknowns.map(name => ({ name, mimeType: 'application/octet-stream', buffer: bytes })),
  ]);
  await saveEntry(page, '常规长条目');
  await expect(dialog(page).getByText('说明.txt', { exact: true })).toBeVisible();
  expect(attachmentsSeen).toEqual([]);
  await button(dialog(page), '编辑条目').click();
  await expect(dialog(page).getByText('说明.txt', { exact: true })).toBeVisible();
  expect(attachmentsSeen).toEqual([]);
  await button(dialog(page), '设为封面 竖图.png').click();
  await expect(button(dialog(page), '清除封面')).toBeVisible();
  await saveEntry(page, '常规长条目');
  await dismiss(page);

  const artDescription = '这张插画使用了冷色调。';
  await beginEntry(page, '插画条目');
  await dialog(page).getByLabel('简介（可选）').fill(artDescription);
  await dialog(page).getByLabel('卡片类型').selectOption('illustration');
  await dialog(page).getByLabel('选择附件文件').setInputFiles(image);
  await saveEntry(page, '插画条目');
  await button(dialog(page), '编辑条目').click();
  await button(dialog(page), '设为封面 竖图.png').click();
  await expect(button(dialog(page), '清除封面')).toBeVisible();
  await saveEntry(page, '插画条目');
  await expect(dialog(page).getByText(artDescription, { exact: true })).toBeVisible();
  await dismiss(page);

  const restarted = await library.restart();
  attachmentsSeen.length = 0;
  await page.goto(restarted);
  await button(group(page, '媒体实验'), '两种卡片').click();
  const regular = card(page, '常规长条目');
  const illustration = card(page, '插画条目');
  const regularCover = regular.getByRole('img', { name: '封面：竖图.png' });
  const illustrationCover = illustration.getByRole('img', { name: '封面：竖图.png' });
  for (const cover of [regularCover, illustrationCover]) {
    await expect.poll(() => cover.evaluate(el => (el as HTMLImageElement).naturalHeight)).toBe(300);
  }
  const normal = (await regular.boundingBox())!;
  const art = (await illustration.boundingBox())!;
  expect(Math.abs(normal.width - art.width)).toBeLessThan(1);
  expect(normal.width).toBeLessThan(320);
  expect(Math.abs(normal.y - art.y)).toBeLessThan(1);
  expect(await regularCover.evaluate(el => getComputedStyle(el).objectFit)).toBe('cover');
  const normalImage = (await regularCover.boundingBox())!;
  const artImage = (await illustrationCover.boundingBox())!;
  expect(normalImage.height).toBeLessThan(200);
  expect(Math.abs(artImage.height / artImage.width - 300 / 120)).toBeLessThan(.01);
  const descriptions = button(page, '显示简介');
  const complete = regular.getByText(long, { exact: true });
  const caption = illustration.getByText(artDescription, { exact: true });
  await expect(descriptions).toHaveAttribute('aria-pressed', 'false');
  await expect(complete).toHaveCount(0);
  await expect(caption).toHaveCount(0);
  await descriptions.click();
  await expect(complete).toBeVisible();
  await expect(caption).toBeVisible();
  expect(await complete.evaluate(el => el.clientHeight >= el.scrollHeight && el.clientWidth >= el.scrollWidth)).toBe(true);
  const [textBox, cardBox] = await Promise.all([complete.boundingBox(), regular.boundingBox()]);
  expect(textBox!.y + textBox!.height).toBeLessThan(cardBox!.y + cardBox!.height);
  const coverPaths = await Promise.all([regularCover, illustrationCover].map(cover => cover.getAttribute('src')));
  const otherGets = () => attachmentsSeen.filter(path => !coverPaths.includes(path));
  expect(otherGets()).toEqual([]);

  await button(regular, '常规长条目').click();
  await expect(dialog(page).getByText('说明.txt', { exact: true })).toBeVisible();
  await expect(dialog(page).getByRole('img', { name: '封面：竖图.png' })).toBeVisible();
  await expect(dialog(page).getByRole('region', { name: /^附件预览/ })).toHaveCount(0);
  expect(otherGets()).toEqual([]);
  const textPreview = page.waitForRequest(request => new URL(request.url()).pathname.endsWith('/preview') && !coverPaths.includes(new URL(request.url()).pathname));
  await button(dialog(page), '预览 说明.txt').click();
  const textPath = new URL((await textPreview).url()).pathname;
  await expect(dialog(page).getByRole('region', { name: '附件预览 说明.txt' })).toContainText(note.replace('\n', ' '));
  await expect(dialog(page).locator('iframe')).toHaveCount(0);
  expect(otherGets()).toEqual([textPath]);
  await button(dialog(page), '关闭预览').click();
  await expect(dialog(page).locator('pre')).toHaveCount(0);
  await button(dialog(page), '编辑条目').click();
  await expect(dialog(page).getByText('说明.txt', { exact: true })).toBeVisible();
  await expect(dialog(page).locator('iframe, audio, video, pre, img')).toHaveCount(0);
  expect(otherGets()).toEqual([textPath]);
  await button(dialog(page), '预览 说明.txt').click();
  await expect(dialog(page).locator('pre')).toBeVisible();
  expect(otherGets()).toEqual([textPath, textPath]);
  const audioPreview = page.waitForRequest(request => {
    const path = new URL(request.url()).pathname;
    return path.endsWith('/preview') && path !== textPath && !coverPaths.includes(path);
  });
  await button(dialog(page), '预览 试听.wav').click();
  const audioPath = new URL((await audioPreview).url()).pathname;
  await expect(dialog(page).locator('pre')).toHaveCount(0);
  const audio = dialog(page).locator('audio');
  await expect.poll(() => audio.evaluate(el => (el as HTMLAudioElement).duration)).toBe(.3);
  await button(dialog(page), '返回').click();
  await expect(dialog(page)).toHaveAccessibleName('常规长条目');
  await expect(dialog(page).locator('pre, audio')).toHaveCount(0);

  for (const name of unknowns) {
    await expect(button(dialog(page), `预览 ${name}`)).toHaveCount(0);
    const downloadLink = dialog(page).getByRole('link', { name: `下载 ${name}`, exact: true });
    await expect(downloadLink).toHaveAttribute('href', /\/download$/);
    const downloading = page.waitForEvent('download');
    await downloadLink.click();
    const download = await downloading;
    expect(download.suggestedFilename()).toBe(name);
    const path = await download.path();
    expect(await readFile(path)).toEqual(bytes);
  }
  const previews = otherGets().filter(path => path.endsWith('/preview'));
  expect(new Set(previews)).toEqual(new Set([textPath, audioPath]));
  expect(previews.filter(path => path === textPath)).toHaveLength(2);
  await button(dialog(page), '编辑条目').click();
  await button(dialog(page), '清除封面').click();
  await expect(button(dialog(page), '设为封面 竖图.png')).toBeVisible();
  await saveEntry(page, '常规长条目');
  await dismiss(page);
  await expect(regularCover).toHaveCount(0);
  await expect(illustrationCover).toBeVisible();

  if (process.env.PERSONAL_DATABASE_E2E_CAPTURE) {
    await page.screenshot({ path: join(process.env.PERSONAL_DATABASE_E2E_CAPTURE, 'frontend-desktop.png') });
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByRole('navigation')).toHaveCount(0);
  await button(page, '展开合集导航').click();
  await button(group(page, '媒体实验'), '全部条目').click();
  await expect(page.getByRole('navigation')).toHaveCount(0);
  await expect(descriptions).toHaveAttribute('aria-pressed', 'true');
  await expect(caption).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  if (process.env.PERSONAL_DATABASE_E2E_CAPTURE) {
    await page.screenshot({ path: join(process.env.PERSONAL_DATABASE_E2E_CAPTURE, 'frontend-narrow.png') });
  }
  await editEntry(page, '插画条目');
  await expect(dialog(page).getByLabel('卡片类型')).toHaveValue('illustration');
  expect(await dialog(page).evaluate(node => node.scrollWidth <= node.clientWidth)).toBe(true);
  await page.reload();
  await expect(descriptions).toHaveAttribute('aria-pressed', 'false');
  await search(page, artDescription);
  await expect(illustration).toBeVisible();
  await expect(caption).toHaveCount(0);
});
