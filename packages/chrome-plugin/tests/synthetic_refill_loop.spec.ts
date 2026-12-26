import { expect, test } from './fixtures';
import { getHarperHighlights, replaceEditorContent } from './testUtils';

const TEST_PAGE_URL = 'http://localhost:8081/synthetic_refill_loop.html';

test('A script refilling a form on every page change does not start a loop with Harper.', async ({
	page,
}) => {
	await page.goto(TEST_PAGE_URL);
	// Harper must be drawing the lint in the text field, so it touches the page.
	await replaceEditorContent(page.locator('#name'), 'This is an test');
	await expect(getHarperHighlights(page).first()).toBeVisible({ timeout: 15000 });
	await page.waitForTimeout(1000);

	const before = await page.evaluate(() => (window as any).refills as number);
	await page.waitForTimeout(3000);
	const after = await page.evaluate(() => (window as any).refills as number);

	// Without the loop, the page settles: a handful of refills at most.
	expect(after - before).toBeLessThan(20);
});
