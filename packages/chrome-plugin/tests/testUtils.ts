import type { BrowserContext, Locator, Page } from '@playwright/test';
import type { LintConfig } from 'harper.js';
import type { Box } from 'lint-framework';
import { expect, test } from './fixtures';

type ScreenPoint = {
	x: number;
	y: number;
};

export async function getBackground(context: BrowserContext) {
	return (
		context.serviceWorkers()[0] ??
		context.backgroundPages()[0] ??
		(await Promise.race([
			context.waitForEvent('serviceworker', { timeout: 90000 }),
			context.waitForEvent('backgroundpage', { timeout: 90000 }),
		]))
	);
}

export async function getExtensionId(context: BrowserContext): Promise<string> {
	const background = await getBackground(context);
	return background.url().split('/')[2];
}

export async function openExtensionPage(
	context: BrowserContext,
	page: Page,
	path: 'popup.html' | 'options.html',
) {
	const extensionId = await getExtensionId(context);
	await page.goto(`chrome-extension://${extensionId}/${path}`);
}

/** Open the options page and expand a `<details>` section (e.g. "Supported Sites"). */
export async function openOptionsSection(context: BrowserContext, page: Page, section: string) {
	await openExtensionPage(context, page, 'options.html');
	await page.locator('details').filter({ hasText: section }).locator('summary').click();
}

export async function getStoredLintConfig(context: BrowserContext): Promise<LintConfig> {
	const background = await getBackground(context);
	return await background.evaluate(async () => {
		const value = await chrome.storage.local.get('lintConfig');
		return JSON.parse(value.lintConfig ?? '{}');
	});
}

export async function getStoredDelay(context: BrowserContext): Promise<number> {
	const background = await getBackground(context);
	return await background.evaluate(async () => {
		const value = await chrome.storage.local.get({ delay: 0 });
		return typeof value.delay === 'number' ? value.delay : 0;
	});
}

/** Read the stored `domainStatus <domain>` override, or `undefined` when none exists. */
export async function getStoredDomainStatus(
	context: BrowserContext,
	domain: string,
): Promise<boolean | undefined> {
	const background = await getBackground(context);
	const key = `domainStatus ${domain}`;
	return await background.evaluate(async (key) => {
		return (await chrome.storage.local.get(key))[key];
	}, key);
}

export async function setStoredDomainStatus(
	context: BrowserContext,
	domain: string,
	enabled: boolean,
): Promise<void> {
	const background = await getBackground(context);
	const key = `domainStatus ${domain}`;
	await background.evaluate(
		async ({ key, enabled }) => {
			await chrome.storage.local.set({ [key]: enabled });
		},
		{ key, enabled },
	);
}

/** Locate the [`Slate`](https://www.slatejs.org/examples/richtext) editor on the page.  */
export function getSlateEditor(page: Page): Locator {
	return page.locator('[data-slate-editor="true"]');
}

/** Locate the [`Lexical`](https://lexical.dev/) editor on the page.  */
export function getLexicalEditor(page: Page): Locator {
	return page.locator('[data-lexical-editor="true"]');
}

/** Locate the ProseMirror editor on the page.  */
export function getProseMirrorEditor(page: Page): Locator {
	return page.locator('.ProseMirror');
}

/** Locate the Draft.js editor on the page (targets #rich-example on draftjs.org). */
export function getDraftEditor(page: Page): Locator {
	return page.locator('#rich-example .public-DraftEditor-content');
}

/** Replace the content of a text editor. */
export async function replaceEditorContent(editorEl: Locator, text: string, softBreaks = false) {
	// Seed form controls in one update so popup tests cannot click lints for partial words.
	// Rich editors still need keyboard selection, deletion, and line breaks.
	if (await isFormElement(editorEl)) {
		await editorEl.fill(text);
		return;
	}

	// Let the editor update its own selection state through its keyboard handler.
	await editorEl.focus();
	await editorEl.press('ControlOrMeta+a');
	await editorEl.press('Backspace');
	// Lexical reads its selection from `selectionchange`, which fires after the deletion. Text inserted
	// before then goes into the deleted node and is lost, so let a couple of frames pass first.
	await editorEl.evaluate(
		() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
	);

	const lines = text.split('\n');
	const breakKey = softBreaks ? 'Shift+Enter' : 'Enter';
	const needsCharacterInput = await editorEl.evaluate((el) =>
		el.classList.contains('public-DraftEditor-content'),
	);

	for (let i = 0; i < lines.length; i++) {
		if (needsCharacterInput) {
			// Draft.js needs character key events at a normal typing cadence for its selection model.
			await editorEl.pressSequentially(lines[i], { delay: 200 });
		} else if (lines[i]) {
			// Native text input updates the editor model without exposing partial words to linting.
			// Firefox rejects empty insertText calls; the break key below creates empty lines.
			await editorEl.page().keyboard.insertText(lines[i]);
		}
		if (i < lines.length - 1) {
			if (lines[i]) {
				// Some editors leave the caret behind inserted text, so put it at the end of the line.
				// On macOS, End scrolls the page instead.
				await editorEl.press(process.platform === 'darwin' ? 'Meta+ArrowRight' : 'End');
				await waitForCaretAfter(editorEl, lines[i]);
			}
			await editorEl.press(breakKey);
		}
	}
}

/**
 * Wait until the caret has stayed directly after `text` for `quietMs`.
 *
 * Some editors (Slate in Firefox, for example) apply inserted text before their own selection
 * catches up, and can leave the caret where it was. A key pressed before the caret settles lands
 * in the wrong place: a break key splits the line at the old position and scrambles the content.
 */
async function waitForCaretAfter(editorEl: Locator, text: string, quietMs = 100) {
	let settledSince: number | undefined;

	await expect
		.poll(
			async () => {
				const caretFollowsText = await editorEl.evaluate((el, text) => {
					if (el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement) {
						return (
							el.selectionStart === el.selectionEnd &&
							el.value.slice(0, el.selectionStart ?? 0).endsWith(text)
						);
					}
					const selection = el.ownerDocument.getSelection();
					if (
						!selection?.isCollapsed ||
						!selection.focusNode ||
						!el.contains(selection.focusNode)
					) {
						return false;
					}
					const beforeCaret = el.ownerDocument.createRange();
					beforeCaret.setStart(el, 0);
					beforeCaret.setEnd(selection.focusNode, selection.focusOffset);
					// Editors such as Slate pad empty nodes with zero-width characters.
					return beforeCaret
						.toString()
						.replace(/[\uFEFF\u200B]/g, '')
						.endsWith(text);
				}, text);

				const now = performance.now();
				if (!caretFollowsText) {
					settledSince = undefined;
					return false;
				}
				settledSince ??= now;
				return now - settledSince >= quietMs;
			},
			{
				message: `The caret should stay after "${text}" for ${quietMs} ms`,
				intervals: [10],
			},
		)
		.toBe(true);
}

/** Locate replacement rows (including explicit empty states) inside Harper's suggestion popup. */
export function getHarperSuggestionRows(page: Page): Locator {
	return page.locator('.harper-container').getByRole('menuitem');
}

/** Locate the Harper highlights on a page. */
export function getHarperHighlights(page: Page): Locator {
	return page.locator('#harper-highlight');
}

export async function waitForHighlightsToSettle(
	page: Page,
	quietMs = 250,
	timeoutMs = 30000,
): Promise<void> {
	let previous: string | undefined;
	let changedAt = performance.now();

	await expect
		.poll(
			async () => {
				const snapshot = await getHarperHighlights(page).evaluateAll((highlights) =>
					JSON.stringify(
						highlights.flatMap((highlight) => {
							const { x, y, width, height } = highlight.getBoundingClientRect();
							const style = getComputedStyle(highlight);
							if (width <= 0 || height <= 0 || style.visibility !== 'visible') return [];
							return [[x, y, width, height, style.borderBottomColor, style.backgroundColor]];
						}),
					),
				);
				const now = performance.now();
				if (snapshot === '[]' || snapshot !== previous) {
					previous = snapshot;
					changedAt = now;
					return false;
				}
				return now - changedAt >= quietMs;
			},
			{
				message: `Visible highlight boxes should stay unchanged for ${quietMs} ms`,
				intervals: [10],
				timeout: timeoutMs,
			},
		)
		.toBe(true);
}

/**
 * Wait for the first Harper highlight to exist and return its screen-space center.
 *
 * We return screen coordinates instead of a DOM node because some editors replace parts of
 * the DOM during updates. Coordinates are still usable even if the original highlight element
 * gets disconnected and recreated.
 */
export async function waitForHarperHighlightCenter(
	page: Page,
	timeoutMs = 30000,
	/** Require that the highlight in question have this "problemText" before returning. */
	problemText: string | null = null,
): Promise<ScreenPoint | null> {
	let highlight = getHarperHighlights(page).first();

	if (problemText != null) {
		highlight = highlight.and(page.locator(`[data-problem-text="${problemText}"]`));
	}

	try {
		await highlight.waitFor({ state: 'visible', timeout: timeoutMs });
	} catch {
		return null;
	}

	const box = await highlight.boundingBox();
	if (box == null || box.width <= 0 || box.height <= 0) {
		return null;
	}

	return {
		x: box.x + box.width / 2,
		y: box.y + box.height / 2,
	};
}

export async function assertLocatorIsFocused(page: Page, loc: Locator) {
	await assertLocatorsResolveEqually(page, loc, page.locator(':focus'));
}

/**  Checks that the two provided locators resolve to the same element. */
export async function assertLocatorsResolveEqually(page: Page, a: Locator, b: Locator) {
	const areSame = await page.evaluate(
		([a, b]) => a === b,
		[await a.elementHandle(), await b.elementHandle()],
	);

	expect(areSame).toBe(true);
}

/** Click the first Harper highlight and check that its popup opens.
 * Returns false if no highlight was found; a missing popup fails the test. */
export async function clickHarperHighlight(
	page: Page,
	/** Require that the highlight be over specific text before clicking it. */
	problemText: string | null = null,
): Promise<boolean> {
	const center = await waitForHarperHighlightCenter(page, undefined, problemText);
	if (center == null) return false;

	await page.mouse.click(center.x, center.y);
	await expect(page.locator('.harper-container')).toBeVisible();
	return true;
}

/**
 * Open the Harper popup by dispatching the same `pointerdown` event Harper receives from
 * the editor itself.
 *
 * This is intentionally different from clicking the floating highlight. Some editors replace
 * parts of the DOM while the popup is opening, which can briefly disconnect and recreate
 * Harper's popup host. Tests for that behavior need to follow the same event path as a real
 * editor interaction.
 */
export async function openHarperPopupFromEditorPointerDown(
	page: Page,
	editor: Locator,
): Promise<boolean> {
	const center = await waitForHarperHighlightCenter(page);
	if (center == null) {
		return false;
	}

	await editor.dispatchEvent('pointerdown', {
		bubbles: true,
		composed: true,
		button: 0,
		buttons: 1,
		clientX: center.x,
		clientY: center.y,
		pointerId: 1,
		pointerType: 'mouse',
		screenX: center.x,
		screenY: center.y,
	});
	await expect(page.locator('.harper-container')).toBeVisible();
	return true;
}

/** Grab the first `<textarea />` on a page. */
export function getTextarea(page: Page): Locator {
	// XPath does not enter the shadow root that contains Harper's feedback textarea.
	return page.locator('xpath=//textarea');
}

/** A string or function that resolves to a test page. */
export type TestPageUrlProvider = string | ((page: Page) => Promise<string>);

/** A function that returns an editor locator. */
export type EditorLocatorProvider = (page: Page) => Locator;

async function resolveTestPage(prov: TestPageUrlProvider, page: Page): Promise<string> {
	if (typeof prov === 'string') {
		return prov;
	} else {
		return await prov(page);
	}
}

/** Exact-match assertion: `toHaveValue` for form elements, `toHaveText` for contenteditable. */
async function assertEditorText(editor: Locator, text: string) {
	if (await isFormElement(editor)) {
		await expect(editor).toHaveValue(text);
	} else {
		await expect(editor).toHaveText(text);
	}
}

/** Substring assertion: `inputValue` for form elements, `toContainText` for contenteditable. */
async function assertEditorContains(editor: Locator, text: string) {
	if (await isFormElement(editor)) {
		await expect.poll(() => editor.inputValue()).toContain(text);
	} else {
		await expect(editor).toContainText(text);
	}
}

async function isFormElement(editor: Locator): Promise<boolean> {
	return editor.evaluate((el) => el.tagName === 'TEXTAREA' || el.tagName === 'INPUT');
}

/** Test applying a basic suggestion and verify cursor position after replacement. */
export async function testBasicSuggestion(
	testPageUrl: TestPageUrlProvider,
	getEditor: EditorLocatorProvider,
	setup?: (page: Page, editor: Locator) => Promise<void>,
) {
	test('Can apply basic suggestion.', async ({ page }) => {
		test.slow();
		const url = await resolveTestPage(testPageUrl, page);
		await page.goto(url);

		const editor = getEditor(page);
		if (setup) {
			await setup(page, editor);
		}
		await replaceEditorContent(editor, 'This is an test');
		await assertEditorText(editor, 'This is an test');
		await waitForHighlightsToSettle(page);

		const opened = await clickHarperHighlight(page, 'an');
		expect(opened).toBe(true);
		const suggestion = page.getByTitle('Click to replace "an" with "a"');
		await expect(suggestion).toBeVisible();
		await suggestion.click();

		await assertEditorText(editor, 'This is a test');
		await expect(editor).toBeFocused();

		// The caret should be right after "a" (pos 9). ArrowRight×3 + Backspace then deletes 'e',
		// which checks the editor's own selection agrees. Wait for each caret move to settle, as
		// keys pressed while an editor is still syncing its selection land in the wrong place.
		await waitForCaretAfter(editor, 'This is a');
		await page.keyboard.press('ArrowRight');
		await page.keyboard.press('ArrowRight');
		await page.keyboard.press('ArrowRight');
		await waitForCaretAfter(editor, 'This is a te');
		await page.keyboard.press('Backspace');
		await assertEditorText(editor, 'This is a tst');

		// Verify typing still works.
		await editor.pressSequentially('e');
		await assertEditorText(editor, 'This is a test');
	});
}

/** Test ignoring a suggestion. */
export async function testCanIgnoreSuggestion(
	testPageUrl: TestPageUrlProvider,
	getEditor: EditorLocatorProvider,
	setup?: (page: Page, editor: Locator) => Promise<void>,
) {
	test('Can ignore suggestion.', async ({ page }) => {
		test.slow();
		const url = await resolveTestPage(testPageUrl, page);
		await page.goto(url);

		const editor = getEditor(page);
		if (setup) {
			await setup(page, editor);
		}

		const testText = 'This is a mistaek.';
		await replaceEditorContent(editor, testText);

		await waitForHighlightsToSettle(page);
		await expect(getHarperHighlights(page)).toHaveCount(1, { timeout: 30000 });

		// Open the popup for the highlight and click Ignore.
		const opened = await clickHarperHighlight(page, 'mistaek');
		expect(opened).toBe(true);

		// The popup captures the editor's cursor state on the next animation frame.
		await page.evaluate(
			() =>
				new Promise<void>((resolve) =>
					requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
				),
		);
		await page.getByTitle('Ignore this lint').click();

		// Wait for highlights to disappear after ignoring.
		await expect(getHarperHighlights(page)).toHaveCount(0, { timeout: 10000 });

		// Nothing should change.
		await assertEditorText(editor, testText);
	});
}

/** Test disabling a lint rule via the block button. */
export async function testCanBlockRuleSuggestion(
	testPageUrl: TestPageUrlProvider,
	getEditor: EditorLocatorProvider,
	setup?: (page: Page, editor: Locator) => Promise<void>,
) {
	test('Can hide with rule block button', async ({ page }) => {
		test.slow();
		const url = await resolveTestPage(testPageUrl, page);
		await page.goto(url);

		const editor = getEditor(page);
		if (setup) {
			await setup(page, editor);
		}
		await replaceEditorContent(editor, 'I could of gone.');
		await waitForHighlightsToSettle(page);

		const opened = await clickHarperHighlight(page);
		expect(opened).toBe(true);

		await page.getByTitle('Disable the ModalOf rule').click();

		await assertHarperHighlightBoxes(page, []);
		await expect(editor).toBeFocused();
	});
}

/** Get highlight bounding boxes sorted by visual position (top to bottom, left to right). */
async function getSortedHighlightBoxes(page: Page) {
	const highlights = getHarperHighlights(page);
	const count = await highlights.count();
	const boxes: NonNullable<Awaited<ReturnType<Locator['boundingBox']>>>[] = [];

	for (let i = 0; i < count; i++) {
		const box = await highlights.nth(i).boundingBox();
		if (box) {
			boxes.push(box);
		}
	}

	boxes.sort((a, b) => (Math.abs(a.y - b.y) > 5 ? a.y - b.y : a.x - b.x));

	return boxes;
}

/** Test multiline suggestion replacement and undo. */
export async function testMultipleSuggestionsAndUndo(
	testPageUrl: TestPageUrlProvider,
	getEditor: EditorLocatorProvider,
	setup?: (page: Page, editor: Locator) => Promise<void>,
) {
	test('Multiple suggestions and undo.', async ({ page }) => {
		test.slow();
		const url = await resolveTestPage(testPageUrl, page);
		await page.goto(url);

		const editor = getEditor(page);
		if (setup) {
			await setup(page, editor);
		}

		// Soft breaks: no false positives from concatenation + correct span alignment.
		await replaceEditorContent(editor, 'Valid words\ntset here.', true);
		await expect(getHarperHighlights(page)).toHaveCount(1, { timeout: 30000 });
		await waitForHighlightsToSettle(page);
		expect(await clickHarperHighlight(page)).toBe(true);
		await page.getByTitle('Click to replace "tset" with "test"').click();
		await assertEditorContains(editor, 'test here');

		await replaceEditorContent(editor, 'The first tset.\nThe second tset.\nThe third tset.');
		await expect(getHarperHighlights(page)).toHaveCount(3, { timeout: 30000 });
		await waitForHighlightsToSettle(page);

		// Get highlights sorted by visual position and click on the middle one
		const sortedBoxes = await getSortedHighlightBoxes(page);
		expect(sortedBoxes.length).toBe(3);
		const box = sortedBoxes[1];
		await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);

		// Move cursor away to test whether it handles race condition
		for (let i = 0; i < 4; i++) {
			await editor.press('ArrowLeft');
		}

		await page.getByTitle('Click to replace "tset" with "test"').click();

		// Wait for the edit before checking the unchanged lines.
		await assertEditorContains(editor, 'second test');

		// Verify only second "tset" was corrected
		await assertEditorContains(editor, 'first tset');
		await assertEditorContains(editor, 'third tset');

		// Undo
		await expect(editor).toBeFocused();
		await editor.press('ControlOrMeta+z');
		await assertEditorContains(editor, 'The second tset');
	});
}

export async function assertHarperHighlightBoxes(
	page: Page,
	boxes: Box[] | Box[][],
): Promise<void> {
	const expectedAlternatives = isBoxAlternatives(boxes) ? boxes : [boxes];
	const highlights = getHarperHighlights(page);

	await expect(highlights).toHaveCount(expectedAlternatives[0].length, { timeout: 24000 });

	const count = await highlights.count();

	const gotBoxes: Box[] = [];
	for (let i = 0; i < count; i++) {
		const box = await highlights.nth(i).boundingBox();
		gotBoxes.push(box!);
	}

	console.log('Got:', gotBoxes);
	console.log('Expected:', boxes);

	for (const gotBox of gotBoxes) {
		expect(gotBox).not.toBeNull();
	}

	const matches = expectedAlternatives.some((expectedBoxes) => {
		let close = false;
		for (const permutation of permutations(expectedBoxes)) {
			if (boxesClose(gotBoxes, permutation)) {
				close = true;
			}
		}
		return close;
	});

	expect(matches).toBe(true);
}

function permutations<T>(items: readonly T[]): T[][] {
	if (items.length <= 1) {
		return [[...items]];
	}

	return items.flatMap((item, index) => {
		const remaining = [...items.slice(0, index), ...items.slice(index + 1)];

		return permutations(remaining).map((permutation) => [item, ...permutation]);
	});
}

/** Create a test to assert that a page has a certain number highlights.
 * Wraps `assertPageHasNHighlights` */
export async function testPageHasNHighlights(testPageUrl: TestPageUrlProvider, n: number) {
	test(`Page has ${n} highlights`, async ({ page }) => {
		const url = await resolveTestPage(testPageUrl, page);
		await page.goto(url);

		// Zero highlights can be observed before linting starts, so retain the
		// observation window for negative checks.
		if (n === 0) {
			await page.waitForTimeout(6000);
		}

		await assertPageHasNHighlights(page, n);
	});
}

/** Assert that the page has a specific number of highlights.
 * Useful for making sure certain patterns are ignored. */
export async function assertPageHasNHighlights(page: Page, n: number) {
	const highlights = getHarperHighlights(page);
	await expect(highlights).toHaveCount(n, { timeout: 12000 });
}

/** An assertion that checks to ensure that two boxes are _approximately_ equal.
 * Leaves wiggle room for floating point error. */
export function assertBoxesClose(a: Box, b: Box) {
	assertClose(a.x, b.x);
	assertClose(a.y, b.y);
	assertClose(a.width, b.width);
	assertClose(a.height, b.height);
}

function isBoxAlternatives(boxes: Box[] | Box[][]): boxes is Box[][] {
	return Array.isArray(boxes[0]);
}

/** Check if an array of baxes is approximately the same as another array of boxes. */
function boxesClose(actual: Box[], expected: Box[]): boolean {
	if (actual.length !== expected.length) return false;

	return actual.every((actualBox, i) => boxClose(actualBox, expected[i]));
}

function boxClose(actual: Box, expected: Box) {
	return (
		close(actual.x, expected.x) &&
		close(actual.y, expected.y) &&
		close(actual.width, expected.width) &&
		close(actual.height, expected.height)
	);
}

function close(actual: number, expected: number) {
	return Math.abs(actual - expected) <= 15;
}

function assertClose(actual: number, expected: number) {
	expect(close(actual, expected)).toBe(true);
}
