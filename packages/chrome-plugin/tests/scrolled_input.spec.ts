import type { Page } from '@playwright/test';
import { expect, test } from './fixtures';
import { getHarperHighlights, replaceEditorContent } from './testUtils';

const TEST_PAGE_URL = 'http://localhost:8081/scrolled_input.html';

// About one and a half times the width of the fields, with the mistake near the middle, so it is
// visible both before and after the field scrolls to the end.
const LONG_TEXT = 'Here is a short line, an test of the scroll.';

/** The left edge of the only highlight inside the input, relative to the input. */
async function highlightOffset(page: Page, id: string): Promise<number | null> {
	const field = (await page.locator(`#${id}`).boundingBox())!;
	const inside = [];

	for (const highlight of await getHarperHighlights(page).all()) {
		const box = await highlight.boundingBox();
		if (box != null && box.y >= field.y && box.y < field.y + field.height) {
			inside.push(box);
		}
	}

	return inside.length === 1 ? inside[0].x - field.x : null;
}

/** The input's horizontal scroll offset, in screen pixels. */
async function scrollOffset(page: Page, id: string): Promise<number> {
	return await page.locator(`#${id}`).evaluate((el: HTMLInputElement) => {
		const scale = el.getBoundingClientRect().width / el.offsetWidth;
		return el.scrollLeft * scale;
	});
}

for (const id of ['plain', 'framed', 'rtl', 'zoomed']) {
	test(`Highlights move with the text when a single-line input scrolls (${id}).`, async ({
		page,
	}) => {
		await page.goto(TEST_PAGE_URL);

		const field = page.locator(`#${id}`);
		await replaceEditorContent(field, LONG_TEXT);
		// Inputs scroll back to the start when they lose focus, so both measurements are taken while
		// the field is focused.
		await field.press('Home');

		await expect.poll(() => highlightOffset(page, id), { timeout: 24000 }).not.toBeNull();
		const before = (await highlightOffset(page, id))!;
		const scrolledBefore = await scrollOffset(page, id);

		// Firefox scrolls a right-to-left field with left-to-right text to the same end for Home and
		// End, so scroll to the other end directly.
		await field.evaluate((el: HTMLInputElement) => {
			el.scrollLeft = el.scrollLeft !== 0 ? 0 : el.dir === 'rtl' ? -el.scrollWidth : el.scrollWidth;
		});
		const scrolled = (await scrollOffset(page, id)) - scrolledBefore;
		// Make sure the field really scrolled, otherwise the test checks nothing.
		expect(Math.abs(scrolled)).toBeGreaterThan(50);

		await expect
			.poll(async () => Math.abs((await highlightOffset(page, id))! - (before - scrolled)))
			.toBeLessThan(1.5);
	});
}

test('Highlights in a single-line input account for its border, direction and alignment.', async ({
	page,
}) => {
	await page.goto(TEST_PAGE_URL);

	const text = 'This is an test.';
	for (const id of ['plain', 'framed', 'rtl', 'centered']) {
		await replaceEditorContent(page.locator(`#${id}`), text);
	}

	const offsets: Record<string, number> = {};
	for (const id of ['plain', 'framed', 'rtl', 'centered']) {
		await expect.poll(() => highlightOffset(page, id), { timeout: 24000 }).not.toBeNull();
		offsets[id] = (await highlightOffset(page, id))!;
	}

	// The text starts after the border and the padding.
	const inset = (id: string) =>
		page.locator(`#${id}`).evaluate((el) => {
			const style = getComputedStyle(el);
			return Number.parseFloat(style.borderLeftWidth) + Number.parseFloat(style.paddingLeft);
		});
	expect(
		Math.abs(offsets.framed - offsets.plain - ((await inset('framed')) - (await inset('plain')))),
	).toBeLessThan(2);

	// The text is short, so it sits at the right edge in a right-to-left field and in the middle
	// of a centered one.
	const width = (await page.locator('#plain').boundingBox())!.width;
	expect(offsets.plain).toBeLessThan(width / 3);
	expect(offsets.centered).toBeGreaterThan(width / 3);
	expect(offsets.centered).toBeLessThan((width * 2) / 3);
	expect(offsets.rtl).toBeGreaterThan((width * 2) / 3);
});
