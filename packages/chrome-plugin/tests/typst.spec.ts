import type { Page } from '@playwright/test';
import { expect, test } from './fixtures';
import {
	clickHarperHighlight,
	getHarperHighlights,
	replaceEditorContent,
	waitForHighlightsToSettle,
} from './testUtils';

// The Typst web app uses CodeMirror 6. A local CodeMirror page keeps these tests independent of
// typst.app, whose editor sometimes failed to load on CI.
const TEST_PAGE_URL = 'http://localhost:8081/codemirror.html';

/** Wait for the CDN module and editor before sending keyboard input. */
async function openEditor(page: Page) {
	await page.goto(TEST_PAGE_URL, { waitUntil: 'domcontentloaded' });
	await expect(page.locator('#status')).toHaveText('Ready', { timeout: 30000 });

	const editor = page.locator('.cm-editor .cm-content[contenteditable="true"]').first();
	await expect(editor).toBeVisible();
	return editor;
}

async function assertHighlightCount(page: Page, count: number) {
	await expect(getHarperHighlights(page)).toHaveCount(count, { timeout: 30000 });
}

test('Typst CodeMirror editor can apply a suggestion', async ({ page }) => {
	test.slow();
	const editor = await openEditor(page);
	await replaceEditorContent(editor, 'This is an test');

	await assertHighlightCount(page, 1);
	await waitForHighlightsToSettle(page);

	expect(await clickHarperHighlight(page)).toBe(true);
	await page.getByTitle('Click to replace "an" with "a"').click();

	await expect(editor).toContainText('This is a test');
});

for (const blankLines of [1, 3, 5]) {
	test(`Typst CodeMirror can apply a suggestion after ${blankLines} blank lines`, async ({
		page,
	}) => {
		test.slow();
		const editor = await openEditor(page);
		await replaceEditorContent(
			editor,
			`This is correct.${'\n'.repeat(blankLines + 1)}This is an test`,
		);

		await assertHighlightCount(page, 1);
		await waitForHighlightsToSettle(page);

		expect(await clickHarperHighlight(page)).toBe(true);
		await page.getByTitle('Click to replace "an" with "a"').click();

		await expect(editor).toContainText('This is correct.');
		await expect(editor).toContainText('This is a test');
		await assertHighlightCount(page, 0);
	});
}

test('Typst CodeMirror handles multiline suggestions distinctly', async ({ page }) => {
	test.setTimeout(120000);
	const editor = await openEditor(page);
	await replaceEditorContent(editor, 'First line an test\nSecond line an test');

	await expect(editor).toContainText('First line an test');
	await expect(editor).toContainText('Second line an test');
	await assertHighlightCount(page, 2);
	await waitForHighlightsToSettle(page);
	const initialHighlightCount = 2;
	expect(await clickHarperHighlight(page)).toBe(true);
	await page.getByTitle('Click to replace "an" with "a"').click();

	const editorText = await editor.innerText();
	expect((editorText.match(/an test/g) ?? []).length).toBe(1);
	expect((editorText.match(/a test/g) ?? []).length).toBe(1);
	await assertHighlightCount(page, initialHighlightCount - 1);
});

test('Typst CodeMirror keeps linting when scrolled into the middle of a tall document', async ({
	page,
}) => {
	test.slow();
	const editor = await openEditor(page);

	// Constrain the editor to a fixed-height scrollable container so `.cm-scroller` scrolls
	// while `.cm-content` extends past both the top and bottom of the viewport.
	await page.addStyleTag({
		content: '#editor { height: 240px; } #editor .cm-editor { height: 100%; }',
	});

	const makePaddingLines = (offset: number) =>
		Array.from({ length: 80 }, (_, i) => `Line ${offset + i + 1} is correct.`).join('\n');
	const content = `${makePaddingLines(0)}\nThis is an test\n${makePaddingLines(80)}`;

	await editor.focus();
	await editor.evaluate((el, text) => {
		const dt = new DataTransfer();
		dt.setData('text/plain', text);
		el.dispatchEvent(
			new ClipboardEvent('paste', {
				clipboardData: dt,
				bubbles: true,
				cancelable: true,
			}),
		);
	}, content);

	const scroller = page.locator('.cm-editor .cm-scroller').first();
	await scroller.evaluate((el) => {
		el.scrollTop = (el.scrollHeight - el.clientHeight) / 2;
	});

	await expect(editor).toContainText('This is an test');
	// Move the caret into the visible middle so CodeMirror does not keep the off-screen
	// end-of-document line mounted and unmount it when clicking the highlight.
	await editor.locator('.cm-line', { hasText: 'Line 80 is correct.' }).click();

	const { top, bottom, innerHeight } = await editor.evaluate((el) => {
		const rect = el.getBoundingClientRect();
		return { top: rect.top, bottom: rect.bottom, innerHeight: window.innerHeight };
	});
	expect(top).toBeLessThan(0);
	expect(bottom).toBeGreaterThan(innerHeight);

	await assertHighlightCount(page, 1);
	await waitForHighlightsToSettle(page);

	expect(await clickHarperHighlight(page, 'an')).toBe(true);
	await page.getByTitle('Click to replace "an" with "a"').click();

	await expect(editor).toContainText('This is a test');
	await assertHighlightCount(page, 0);
});
