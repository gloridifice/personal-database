import type { Locator } from '@playwright/test';
import { expect, test } from './fixtures';

test('the desktop divider resizes navigation and gives the width back to the catalog', async ({ page, library }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(library.origin);
  const divider = page.getByRole('separator', { name: '调整侧栏宽度' });
  const main = page.getByRole('main');
  const catalogX = async () => (await main.boundingBox())!.x;
  const initial = await catalogX();
  await page.getByRole('button', { name: '作者管理' }).focus();
  await page.keyboard.press('Tab');
  await expect(divider).toBeFocused();
  const handle = (await divider.boundingBox())!;
  const x = handle.x + handle.width / 2;
  const y = handle.y + handle.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 80, y, { steps: 4 });
  await expect(divider).toHaveCSS('outline-width', '0px');
  await page.mouse.up();
  await expect.poll(catalogX).toBeGreaterThan(initial + 60);

  await divider.press('End');
  const maximum = await catalogX();
  await divider.press('ArrowRight');
  expect(await catalogX()).toBe(maximum);
  await divider.press('ArrowLeft');
  await expect.poll(catalogX).toBeLessThan(maximum);
  await divider.press('Home');
  await expect.poll(catalogX).toBeLessThan(initial);
  await divider.dblclick();
  await expect.poll(catalogX).toBe(initial);

  const catalogWidth = async () => (await main.boundingBox())!.width;
  const initialWidth = await catalogWidth();
  await page.evaluate(() => { document.documentElement.dir = 'rtl'; });
  await divider.press('ArrowLeft');
  await expect.poll(catalogWidth).toBeLessThan(initialWidth);
  await divider.press('ArrowRight');
  await expect.poll(catalogWidth).toBe(initialWidth);

  await page.setViewportSize({ width: 390, height: 720 });
  await expect(divider).toBeHidden();
  expect(await catalogX()).toBe(0);
});

test('the right-side tools stay vertically centered when scrolling filtered cards', async ({ page, request, library }) => {
  const api = `${library.origin}/api`;
  const response = await request.post(`${api}/collections`, { data: { name: '设计资料与长期阅读' }, failOnStatusCode: true });
  const { id } = await response.json();
  const listName = '待整理的参考资料';
  const list = await request.post(`${api}/collections/${id}/lists`, { data: { name: listName }, failOnStatusCode: true });
  const { id: listId } = await list.json();
  for (let i = 1; i <= 30; i++) {
    await request.post(`${api}/collections/${id}/entries`, { failOnStatusCode: true, data: {
      title: `图谱 ${i}`, card_type: 'regular', description: '', author_ids: [], links: [], list_ids: [listId], tag_ids: [],
    } });
  }
  await page.setViewportSize({ width: 1000, height: 520 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto(library.origin);
  await page.getByRole('button', { name: listName, exact: true }).click();
  const search = page.getByRole('searchbox');
  await search.fill('图谱');
  await search.press('Enter');
  await expect(page.getByRole('heading', { name: '搜索结果' })).toBeVisible();
  await expect(page.getByRole('article')).toHaveCount(30);
  const toolbar = page.getByRole('complementary', { name: '列表视图工具' });
  const top = toolbar.getByRole('button', { name: '回到顶部' });
  const centerOffset = () => toolbar.evaluate(node => {
    const box = node.getBoundingClientRect();
    return Math.abs(box.top + box.height / 2 - window.innerHeight / 2);
  });
  await expect.poll(centerOffset).toBeLessThan(1);
  await page.mouse.move(600, 430);
  await page.mouse.wheel(0, 650);
  const scrollY = () => page.evaluate(() => window.scrollY);
  await expect.poll(scrollY).toBeGreaterThan(350);
  await expect.poll(centerOffset).toBeLessThan(1);
  await top.click();
  await expect.poll(scrollY).toBe(0);
  await expect(search).toHaveValue('图谱');
  await expect(page.getByRole('article')).toHaveCount(30);

  async function expectRailClearance(control: Locator) {
    const [target, rail] = await Promise.all([control.boundingBox(), toolbar.boundingBox()]);
    expect(target!.x + target!.width).toBeLessThan(rail!.x);
  }
  await page.setViewportSize({ width: 720, height: 450 });
  const edit = page.getByRole('main').getByRole('button', { name: '编辑列表', exact: true });
  await expectRailClearance(edit);
  await edit.click();
  await expect(page.getByRole('dialog')).toHaveAccessibleName('编辑列表');
  await page.keyboard.press('Escape');

  await page.setViewportSize({ width: 320, height: 568 });
  await search.fill('没有记录');
  await search.press('Enter');
  await expect(page.getByRole('heading', { name: '没有匹配的条目' })).toBeVisible();
  await expect.poll(centerOffset).toBeLessThan(1);
  const clear = page.getByRole('button', { name: '清空搜索' });
  await expectRailClearance(clear);
  await clear.click();
  await expect(search).toHaveValue('');

  await page.getByRole('button', { name: '展开合集导航' }).click();
  await expect(toolbar).toBeHidden();
  await page.getByRole('button', { name: '收起合集导航' }).click();
  await expect(toolbar).toBeVisible();
});

test.describe('触屏设备上的鼠标', () => {
  test.use({ hasTouch: true, viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' });

  test('鼠标只显示当前悬停标题行的合集操作', async ({ page, request, library }) => {
    for (const name of ['参考资料', '其他资料']) {
      await request.post(`${library.origin}/api/collections`, { data: { name }, failOnStatusCode: true });
    }
    await page.goto(library.origin);
    await page.getByRole('button', { name: '展开合集导航' }).tap();
    const tags = page.getByRole('button', { name: '标签管理：参考资料' });
    const other = page.getByRole('button', { name: '标签管理：其他资料' });
    const visible = () => tags.evaluate(el => el.checkVisibility({ checkOpacity: true }));
    await expect.poll(visible).toBe(true);

    await page.getByRole('navigation').getByText('参考资料', { exact: true }).hover();
    await expect.poll(visible).toBe(true);
    await expect.poll(() => other.evaluate(el => el.checkVisibility({ checkOpacity: true }))).toBe(false);
    await page.getByRole('region', { name: '参考资料', exact: true }).getByRole('button', { name: '全部条目' }).hover();
    await expect.poll(visible).toBe(false);
  });
});

// Existing CRUD tests use the pointer. Exercise keyboard focus while controls
// disappear (collapsed rows, mobile nav, search clear button and modal).
for (const narrow of [false, true]) {
  test(`键盘浏览、清空与回焦（${narrow ? '窄屏，减少动态效果' : '桌面，正常动效'}）`, async ({ page, library }) => {
    const created = await page.request.post(`${library.origin}/api/collections`, { data: { name: '参考资料' } });
    expect(created.ok()).toBe(true);
    const { id } = await created.json();
    expect((await page.request.post(`${library.origin}/api/collections/${id}/lists`, { data: { name: '待读' } })).ok()).toBe(true);
    await page.emulateMedia({ reducedMotion: narrow ? 'reduce' : 'no-preference' });
    if (narrow) await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(library.origin);
    const toggle = page.getByRole('button', { name: '展开合集导航' });
    if (narrow) await toggle.press('Enter');
    const group = page.getByRole('button', { name: '参考资料', exact: true });
    const tags = page.getByRole('button', { name: '标签管理：参考资料' });
    const tagsVisible = () => tags.evaluate(el => el.checkVisibility({ checkOpacity: true }));
    if (!narrow) {
      await expect.poll(tagsVisible).toBe(false);
      await group.getByText('参考资料', { exact: true }).hover();
      await expect.poll(tagsVisible).toBe(true);
      await page.mouse.move(0, 0);
      await expect.poll(tagsVisible).toBe(false);
    }
    await group.press('Space');
    await expect(group).toHaveAttribute('aria-expanded', 'false');
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: '新建列表：参考资料' })).toBeFocused();
    await page.keyboard.press('Tab');
    await expect(tags).toBeFocused();
    await expect.poll(tagsVisible).toBe(true);
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: '编辑合集：参考资料' })).toBeFocused();
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: '回收站', exact: true })).toBeFocused();
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: '作者管理' })).toBeFocused();
    await group.press('Enter');
    const list = page.getByRole('button', { name: '待读', exact: true });
    await list.press('Tab');
    await expect(page.getByRole('button', { name: '编辑列表：待读' })).toBeFocused();
    await list.press('Enter');
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('待读');
    if (narrow) await expect(page.getByRole('navigation')).toHaveCount(0);
    await page.keyboard.press('Control+k');
    const search = page.getByRole('searchbox', { name: '搜索条目' });
    await expect(search).toBeFocused();
    await search.fill('图谱');
    await expect(page.getByRole('heading', { name: '没有匹配的条目' })).toBeVisible();
    await search.press('Tab');
    await page.keyboard.press('Enter');
    await expect(search).toBeFocused();
    await expect(page.getByRole('heading', { name: '这个列表还没有条目' })).toBeVisible();
    const create = page.getByRole('button', { name: '新建条目' });
    await create.press('Enter');
    await expect(page.getByRole('dialog')).toBeVisible();
    await page.keyboard.press('Control+k');
    await expect(search).not.toBeFocused();
    if (narrow) {
      await page.setViewportSize({ width: 320, height: 400 });
      const editor = page.getByRole('dialog');
      await editor.getByLabel('副标题（可选）').press('Tab');
      const description = editor.getByLabel('简介（可选）');
      await expect(description).toBeFocused();
      const field = (await description.boundingBox())!;
      const save = (await editor.getByRole('button', { name: '保存条目' }).boundingBox())!;
      expect(field.y + field.height).toBeLessThanOrEqual(save.y);
    }
    await page.keyboard.press('Escape');
    await expect(create).toBeFocused();
    await expect(page.getByRole('dialog')).toHaveCount(0);
  });
}
