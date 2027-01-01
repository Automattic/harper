import { expect, test } from './fixtures';
import {
	assertLocatorIsFocused,
	clickHarperHighlight,
	getBackground,
	getHarperHighlights,
	getTextarea,
	replaceEditorContent,
	testBasicSuggestion,
	testCanBlockRuleSuggestion,
	testCanIgnoreSuggestion,
	testMultipleSuggestionsAndUndo,
} from './testUtils';

const TEST_PAGE_URL = 'http://localhost:8081/simple_textarea.html';

testBasicSuggestion(TEST_PAGE_URL, getTextarea);
testCanIgnoreSuggestion(TEST_PAGE_URL, getTextarea);
testCanBlockRuleSuggestion(TEST_PAGE_URL, getTextarea);
testMultipleSuggestionsAndUndo(TEST_PAGE_URL, getTextarea);

test('Keeps the textarea typable after opening a suggestion with a click', async ({ page }) => {
	await page.goto(TEST_PAGE_URL);

	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'This word is misspellled.');

	expect(await clickHarperHighlight(page)).toBe(true);
	await page.locator('.harper-container').waitFor({ state: 'visible' });
	await assertLocatorIsFocused(page, editor);

	const valueBeforeDelete = await editor.inputValue();
	await page.keyboard.press('Delete');
	expect(await editor.inputValue()).not.toBe(valueBeforeDelete);
});

test('Focuses suggestions when opening the popup with the activation key', async ({
	browserName,
	context,
	page,
}) => {
	test.skip(
		browserName === 'firefox',
		'Firefox MV3 background context is not exposed reliably in playwright-webextext.',
	);
	const background = await getBackground(context);
	await background.evaluate(() => chrome.storage.local.set({ activationKey: 'shift' }));
	await page.goto(TEST_PAGE_URL);

	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'This is an test.');
	await page.locator('#harper-highlight').waitFor({ state: 'visible' });

	await page.keyboard.press('Shift');
	await page.waitForTimeout(50);
	await page.keyboard.press('Shift');

	const firstSuggestion = page.getByTitle('Click to replace "an" with "a"');
	await firstSuggestion.waitFor({ state: 'visible' });
	// The row lives in the popup's shadow root, so `:focus` also matches its host.
	await expect(firstSuggestion).toBeFocused();

	await page.keyboard.press('Escape');
	await page.locator('.harper-container').waitFor({ state: 'hidden' });
	await assertLocatorIsFocused(page, editor);

	await page.keyboard.press('Shift');
	await page.waitForTimeout(50);
	await page.keyboard.press('Shift');
	await firstSuggestion.waitFor({ state: 'visible' });
	await expect(firstSuggestion).toBeFocused();

	await page.keyboard.press('Enter');
	await expect(editor).toHaveValue('This is a test.');
});

test('Dismisses a click-opened popup when clicking outside its highlight', async ({ page }) => {
	await page.goto(TEST_PAGE_URL);

	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'This word is misspellled.');

	expect(await clickHarperHighlight(page)).toBe(true);
	await page.locator('.harper-container').waitFor({ state: 'visible' });

	await editor.click({ position: { x: 2, y: 2 } });

	await page.locator('.harper-container').waitFor({ state: 'hidden' });
	await assertLocatorIsFocused(page, editor);
});

test('Splits a highlight across a wrapped word', async ({ page }) => {
	await page.goto(TEST_PAGE_URL);
	await page.addStyleTag({
		content:
			'textarea { font: 16px/20px monospace; width: 4.5ch; height: 80px; padding: 0; border: 0; }',
	});

	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'mistaek');
	const highlights = page.locator('#harper-highlight[data-problem-text="mistaek"]');
	await expect(highlights).toHaveCount(2);

	const boxes = await highlights.evaluateAll((elements) =>
		elements
			.map((element) => {
				const { x, y, width, height } = element.getBoundingClientRect();
				return { x, y, width, height };
			})
			.sort((a, b) => a.y - b.y),
	);
	const [first, second] = boxes;
	const field = (await editor.boundingBox())!;
	const characterWidth = field.width / 4.5;
	expect(first.x).toBeCloseTo(field.x, 0);
	expect(second.x).toBeCloseTo(field.x, 0);
	// Browsers can snap text rectangles to different fractional pixels.
	expect(Math.abs(first.y - field.y)).toBeLessThanOrEqual(2);
	expect(Math.abs(second.y - first.y - 20)).toBeLessThanOrEqual(1);
	for (const box of boxes) {
		expect(Math.abs(box.height - 20)).toBeLessThanOrEqual(3);
	}
	expect(first.width / characterWidth).toBeCloseTo(4, 0);
	expect(second.width / characterWidth).toBeCloseTo(3, 0);
});

test('Moves and clips highlights when the textarea scrolls', async ({ page }) => {
	await page.goto(TEST_PAGE_URL);
	await page.addStyleTag({
		content:
			'textarea { font: 16px/20px monospace; width: 200px; height: 60px; padding: 0; border: 0; }',
	});

	const editor = getTextarea(page);
	// Seed the value before focus so filling it cannot scroll the caret to the end.
	await editor.evaluate((field: HTMLTextAreaElement) => {
		field.value = '\nmistaek\n\n\n\n\n\nmisspellled\nThe end.';
		field.setSelectionRange(0, 0);
	});
	await editor.focus();
	await expect.poll(() => editor.evaluate((field) => field.scrollTop)).toBe(0);
	const upper = page.locator('#harper-highlight[data-problem-text="mistaek"]');
	const lower = page.locator('#harper-highlight[data-problem-text="misspellled"]');
	await expect(upper).toBeVisible();
	await expect(lower).toHaveCount(0);
	const initial = (await upper.boundingBox())!;

	await editor.evaluate((element) => {
		element.scrollTop = 20;
	});
	await expect
		.poll(async () => {
			const box = await upper.boundingBox();
			return box ? Math.abs(box.y - (initial.y - 20)) : Number.POSITIVE_INFINITY;
		})
		.toBeLessThanOrEqual(1);

	await editor.evaluate((element) => {
		element.scrollTop = element.scrollHeight;
	});
	await expect(lower).toBeVisible();
	await expect(upper).toHaveCount(0);
	const field = (await editor.boundingBox())!;
	const bottom = (await lower.boundingBox())!;
	expect(bottom.y).toBeGreaterThan(field.y);
	expect(bottom.y + bottom.height).toBeLessThanOrEqual(field.y + field.height);
});

test.describe('textarea lint delay', () => {
	test.skip(
		({ browserName }) => browserName === 'firefox',
		'Firefox MV3 background context is not exposed reliably in playwright-webextext.',
	);

	test('Remaps textarea highlights during lint delay when typing before a lint', async ({
		page,
		context,
	}) => {
		const background = await getBackground(context);
		await background.evaluate(async () => {
			await chrome.storage.local.set({ delay: 10000 });
		});

		await page.goto(TEST_PAGE_URL);

		const editor = getTextarea(page);
		await replaceEditorContent(editor, 'This is an test');

		const highlight = getHarperHighlights(page).first();
		await highlight.waitFor({ state: 'visible' });
		const before = await highlight.boundingBox();
		expect(before).not.toBeNull();

		await editor.evaluate((el: HTMLTextAreaElement) => {
			el.setSelectionRange('This is '.length, 'This is '.length);
			el.focus();
		});
		await editor.pressSequentially('really ');

		await expect
			.poll(async () => (await highlight.boundingBox())?.x ?? null, { timeout: 2000 })
			.toBeGreaterThan((before?.x ?? 0) + 35);
	});

	test('Hides stale textarea highlights during lint delay when editing inside a lint', async ({
		page,
		context,
	}) => {
		const background = await getBackground(context);
		await background.evaluate(async () => {
			await chrome.storage.local.set({ delay: 10000 });
		});

		await page.goto(TEST_PAGE_URL);

		const editor = getTextarea(page);
		await replaceEditorContent(editor, 'This is an test');

		const highlights = getHarperHighlights(page);
		await highlights.first().waitFor({ state: 'visible' });

		await editor.evaluate((el: HTMLTextAreaElement) => {
			el.setSelectionRange('This is a'.length, 'This is a'.length);
			el.focus();
		});
		await editor.pressSequentially('x');

		await expect.poll(async () => await highlights.count(), { timeout: 2000 }).toBe(0);
	});
});

test('Can dismiss with escape key', async ({ page }) => {
	test.slow();
	await page.goto(TEST_PAGE_URL);

	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'This is an test.');

	await page.waitForTimeout(1000);

	await clickHarperHighlight(page);

	await page.locator('.harper-container').waitFor({ state: 'visible' });

	await page.keyboard.press('Escape');

	await page.locator('.harper-container').waitFor({ state: 'hidden' });

	await assertLocatorIsFocused(page, editor);
});
