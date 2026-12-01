import { expect, test } from './fixtures';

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
    await group.press('Space');
    await expect(group).toHaveAttribute('aria-expanded', 'false');
    await page.keyboard.press('Tab');
    await expect(page.getByRole('button', { name: '作者管理' })).toBeFocused();
    await group.press('Enter');
    await page.getByRole('button', { name: '待读', exact: true }).press('Enter');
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
    await page.keyboard.press('Escape');
    await expect(create).toBeFocused();
    await expect(page.getByRole('dialog')).toHaveCount(0);
  });
}
