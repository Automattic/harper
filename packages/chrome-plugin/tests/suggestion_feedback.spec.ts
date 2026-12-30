import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import type { Page } from '@playwright/test';
import { packWeirpackFiles } from 'harper.js';
import { withAnalytics } from './analyticsFixture';
import { expect, test } from './fixtures';
import {
	clickHarperHighlight,
	getBackground,
	getTextarea,
	openExtensionPage,
	replaceEditorContent,
} from './testUtils';

const pageUrl = 'http://localhost:8081/simple_textarea.html';

// Keep tests with the same build on one worker.
test.describe.configure({ mode: 'default' });

async function openSuggestion(page: Page, text = 'This is an test.') {
	await page.goto(pageUrl);
	await replaceEditorContent(getTextarea(page), text);
	expect(await clickHarperHighlight(page)).toBe(true);
}

const stars = withAnalytics(1);
const reports = withAnalytics(0);
const starsWithContext = withAnalytics(1, false, true);
const passage = 'The example uses an test to check the report.';
const excerpt = 'e example uses an test to check ';

for (const { text, kind, scheme, foreground } of [
	{ text: 'This is an test.', kind: 'Miscellaneous', scheme: 'light', foreground: 'rgb(0, 0, 0)' },
	{
		text: 'This is a test..',
		kind: 'Formatting',
		scheme: 'dark',
		foreground: 'rgb(255, 255, 255)',
	},
] as const) {
	stars(`Uses the ${kind} lint color in ${scheme} mode`, async ({ page }) => {
		await page.emulateMedia({ colorScheme: scheme });
		await openSuggestion(page, text);
		const header = page.locator('.harper-kind');
		await expect(header).toHaveText(kind);
		const accent = await header.evaluate((element) => getComputedStyle(element).borderBottomColor);
		const firstStar = page.getByRole('radio', { name: '1 out of 5' });
		const icon = page.locator('.harper-feedback-star svg').first();
		await firstStar.hover();
		await expect(icon).toHaveCSS('fill', accent);
		await firstStar.press('Space');
		await page.mouse.move(0, 0);
		await expect(icon).toHaveCSS('fill', accent);
		await expect(page.locator('.harper-feedback-star').first()).toHaveCSS('outline-color', accent);
		const send = page.getByRole('button', { name: 'Send', exact: true });
		await expect(send).toHaveCSS('background-color', accent);
		await expect(send).toHaveCSS('color', foreground);
	});
}

test('Keeps the same feedback control after reopening a lint in the configured build', async ({
	page,
}) => {
	await openSuggestion(page);
	const control = page.locator('.harper-report-link, .harper-feedback');
	await expect(control).toHaveCount(1);
	const original = await control.evaluate((element) => element.className);
	await page.keyboard.press('Escape');
	await expect(control).toBeHidden();
	await page.setViewportSize({ width: 640, height: 680 });
	expect(await clickHarperHighlight(page)).toBe(true);
	await expect(control).toHaveClass(original);
});

reports(
	'Opens the original report form instead of showing stars at zero odds',
	async ({ browserName, context, page }) => {
		await page.goto(pageUrl);
		await replaceEditorContent(getTextarea(page), passage);
		expect(await clickHarperHighlight(page, 'an')).toBe(true);
		const report = page.getByRole('button', { name: 'Report', exact: true });
		await expect(report).toBeVisible();
		await expect(page.locator('.harper-feedback')).toHaveCount(0);
		if (browserName === 'firefox') return;
		const background = await getBackground(context);
		await context.route('https://writewithharper.com/latestversion', (route) =>
			route.fulfill({ status: 204 }),
		);
		await report.click();
		await expect
			.poll(() =>
				background.evaluate(async () => (await chrome.storage.local.get('popupState')).popupState),
			)
			.toEqual({
				page: 'report-error',
				rule_id: 'AnA',
				example: excerpt,
				feedback: '',
			});

		// A direct background message must also fail, even if fetch would succeed.
		await background.evaluate(() => {
			globalThis.fetch = async () => new Response(null, { status: 204 });
		});
		await openExtensionPage(context, page, 'popup.html');
		const response = await page.evaluate(() =>
			chrome.runtime.sendMessage({
				kind: 'submitSuggestionFeedback',
				ruleId: 'AnA',
				rating: 5,
				comment: '',
			}),
		);
		expect(response).toEqual({ kind: 'submitSuggestionFeedback', success: false });
	},
);

stars(
	'Rates suggestions by keyboard and keeps the comment until cancel or close',
	async ({ page }) => {
		await page.setViewportSize({ width: 800, height: 680 });
		await page.emulateMedia({ colorScheme: 'light' });
		await openSuggestion(page);
		const editor = getTextarea(page);

		const rating = page.getByRole('radiogroup', { name: 'How helpful was this suggestion?' });
		await expect(page.locator('.harper-report-link')).toHaveCount(0);
		const firstStar = rating.getByRole('radio', { name: '1 out of 5' });
		const secondStar = rating.getByRole('radio', { name: '2 out of 5' });
		const thirdStar = rating.getByRole('radio', { name: '3 out of 5' });
		const comment = page.getByRole('textbox', { name: 'Anything else to add? Optional' });

		await thirdStar.hover();
		await expect(thirdStar).not.toBeChecked();
		await expect(comment).toBeHidden();
		await firstStar.press('ArrowRight');
		await expect(secondStar).toBeFocused();
		await expect(secondStar).toBeChecked();
		await expect(comment).toBeVisible();
		const popupFont = await page
			.locator('.harper-popup')
			.evaluate((popup) => getComputedStyle(popup).fontFamily);
		await expect(comment).toHaveCSS('font-family', popupFont);
		const send = page.getByRole('button', { name: 'Send', exact: true });
		await expect(send).toBeEnabled();
		await comment.fill('An optional comment');
		await comment.press('ArrowLeft');
		await expect(comment).toBeFocused();
		await page.setViewportSize({ width: 640, height: 680 });
		await secondStar.press('ArrowRight');
		await expect(thirdStar).toBeChecked();
		await expect(comment).toHaveValue('An optional comment');

		await page.getByRole('button', { name: 'Cancel' }).click();
		await expect(firstStar).toBeFocused();
		await expect(firstStar).not.toBeChecked();
		await expect(comment).toBeHidden();
		await firstStar.press('Space');
		await expect(comment).toHaveValue('');
		await comment.fill('A new draft');
		await comment.press('Escape');
		await expect(rating).toBeHidden();
		await expect(editor).toHaveValue('This is an test.');

		expect(await clickHarperHighlight(page)).toBe(true);
		await expect(firstStar).not.toBeChecked();
		await firstStar.click();
		await expect(comment).toHaveValue('');
	},
);

stars(
	'Uses a compact panel that fits the viewport and skips motion when requested',
	async ({ page }) => {
		await page.setViewportSize({ width: 380, height: 520 });
		await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
		await openSuggestion(page);
		await page.getByRole('radio', { name: '5 out of 5' }).click();

		const flyout = page.locator('.harper-flyout');
		await expect(flyout).toHaveCSS('width', '190px');
		await expect(page.locator('.harper-feedback-more')).toHaveCSS('animation-name', 'none');
		await expect
			.poll(async () => {
				const box = await flyout.boundingBox();
				return (
					box !== null &&
					box.x >= 0 &&
					box.y >= 0 &&
					box.x + box.width <= 380 &&
					box.y + box.height <= 520
				);
			})
			.toBe(true);
		// A random tip can use some of the available height. The form must remain reachable.
		const send = page.getByRole('button', { name: 'Send', exact: true });
		await send.scrollIntoViewIfNeeded();
		await expect(send).toBeInViewport();

		await page.setViewportSize({ width: 640, height: 680 });
		await expect(flyout).toHaveCSS('width', '246px');
		await expect(page.getByRole('radio', { name: '5 out of 5' })).toBeChecked();
	},
);

stars(
	'Submits the disclosed payload only on Send and keeps the comment for retry',
	async ({ browserName, context, page }) => {
		test.skip(
			browserName === 'firefox',
			'Requires a Chromium service worker to mock background fetch.',
		);
		const background = await getBackground(context);
		const mockKey = 'harperSuggestionFeedbackMock' as const;
		const endpoint = 'https://writewithharper.com/api/suggestion-feedback';
		type Mock = {
			requests: {
				method?: string;
				credentials?: string;
				redirect?: string;
				fields: Record<string, unknown>;
			}[];
			finish?: (status: number) => void;
		};
		await background.evaluate(
			({ key, endpoint }) => {
				const mock: Mock = { requests: [] };
				Object.assign(globalThis, { [key]: mock });
				const fetchOriginal = globalThis.fetch;
				globalThis.fetch = (input, init) => {
					if (String(input) !== endpoint) return fetchOriginal(input, init);
					if (!(init?.body instanceof FormData)) throw new Error('Expected a form body');
					mock.requests.push({
						method: init.method,
						credentials: init.credentials,
						redirect: init.redirect,
						fields: Object.fromEntries(init.body),
					});
					return new Promise<Response>((resolve) => {
						mock.finish = (status) => resolve(new Response(null, { status }));
					});
				};
			},
			{ key: mockKey, endpoint },
		);
		const requests = () =>
			background.evaluate(
				(key) => (globalThis as unknown as Record<typeof key, Mock>)[key].requests,
				mockKey,
			);
		const respond = (status: number) =>
			background.evaluate(
				({ key, status }) =>
					(globalThis as unknown as Record<typeof key, Mock>)[key].finish?.(status),
				{ key: mockKey, status },
			);
		const commit = execFileSync('git', ['rev-parse', '--verify', 'HEAD'], {
			encoding: 'utf8',
		}).trim();
		const open = async () => {
			expect(await clickHarperHighlight(page)).toBe(true);
			await page.getByRole('radio', { name: '4 out of 5' }).click();
		};
		const send = page.getByRole('button', { name: 'Send', exact: true });
		const comment = page.getByRole('textbox', { name: 'Anything else to add? Optional' });
		const status = page.locator('.harper-feedback').getByRole('status');
		const options = await context.newPage();
		await openExtensionPage(context, options, 'options.html');
		const names = ['FirstFeedbackRule', 'SecondFeedbackRule'];
		const hashes = [];
		for (const name of names) {
			const buffer = Buffer.from(
				packWeirpackFiles(
					new Map([
						[
							'manifest.json',
							JSON.stringify({
								name,
								author: 'Test',
								version: '1',
								description: 'Feedback test',
								license: 'MIT',
							}),
						],
						[
							`${name}.weir`,
							'expr main banana\nlet message "Feedback test."\nlet description "Feedback test."\nlet kind "Style"\nlet becomes "apple"',
						],
					]),
				),
			);
			hashes.push(createHash('sha256').update(buffer).digest('hex'));
			await options.locator('input[type=file]').setInputFiles({
				name: `${name}.weirpack`,
				mimeType: 'application/octet-stream',
				buffer,
			});
			await expect(options.getByRole('button', { name: `Remove ${name}` })).toBeVisible();
		}
		await page.bringToFront();
		await page.goto(pageUrl);
		await replaceEditorContent(getTextarea(page), 'This is an test.');
		await open();
		await comment.fill('Discard this.');
		await page.getByRole('button', { name: 'Cancel', exact: true }).click();
		expect(await requests()).toEqual([]);

		await page.getByRole('radio', { name: '4 out of 5' }).click();
		await expect(page.getByText(/hashes of all installed Weirpacks/)).toBeVisible();
		await comment.fill('  Helpful.  ');
		await send.evaluate((button: HTMLButtonElement) => button.click());
		await expect(send).toBeEnabled();
		expect(await requests()).toEqual([]);
		await send.click();
		await page
			.getByRole('radio', { name: '4 out of 5' })
			.dispatchEvent('keydown', { key: 'ArrowRight' });
		await expect(page.getByRole('button', { name: 'Sending…' })).toBeDisabled();
		await expect.poll(requests).toEqual([
			{
				method: 'POST',
				credentials: 'omit',
				redirect: 'error',
				fields: {
					rule_id: 'AnA',
					rating: '4',
					comment: 'Helpful.',
					commit_hash: commit,
					weirpack_hashes: JSON.stringify(hashes.sort()),
				},
			},
		]);
		await respond(503);
		await expect(status).toHaveText('Could not send feedback. Try again.');
		await expect(comment).toHaveValue('  Helpful.  ');
		await send.click();
		await expect.poll(async () => (await requests()).length).toBe(2);
		await respond(204);
		await expect(status).toHaveText('Feedback sent. Thank you!');
		await expect(send).toBeHidden();

		await page.keyboard.press('Escape');
		await expect(status).toBeHidden();
		await options.bringToFront();
		for (const name of names) {
			const remove = options.getByRole('button', { name: `Remove ${name}` });
			await remove.click();
			await expect(remove).toBeHidden();
		}
		await options.close();
		await page.bringToFront();
		await open();
		await comment.fill('   ');
		await send.click();
		await expect
			.poll(async () => (await requests())[2]?.fields)
			.toEqual({
				rule_id: 'AnA',
				rating: '4',
				commit_hash: commit,
				weirpack_hashes: '[]',
			});
		await page.keyboard.press('Escape');
		await expect(status).toBeHidden();
		await open();
		await respond(204);
		await expect(send).toBeEnabled();
		await expect(status).toHaveText('');
	},
);

starsWithContext(
	'Previews the report excerpt and lets the writer edit or remove it',
	async ({ browserName, context, page }) => {
		test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
		const background = await getBackground(context);
		await background.evaluate(() => {
			const contexts: (FormDataEntryValue | null)[] = [];
			Object.assign(globalThis, { harperFeedbackContexts: contexts });
			const fetchOriginal = globalThis.fetch;
			globalThis.fetch = async (input, init) => {
				if (String(input) !== 'https://writewithharper.com/api/suggestion-feedback') {
					return fetchOriginal(input, init);
				}
				if (!(init?.body instanceof FormData)) throw new Error('Expected a form body');
				contexts.push(init.body.get('context'));
				return new Response(null, { status: 204 });
			};
		});
		const contexts = () =>
			background.evaluate(() => Reflect.get(globalThis, 'harperFeedbackContexts'));
		const field = page.getByRole('textbox', { name: 'Text to share (optional)' });
		const send = page.getByRole('button', { name: 'Send', exact: true });
		await page.goto(pageUrl);
		await replaceEditorContent(getTextarea(page), passage);
		for (const text of [excerpt, 'an test', '']) {
			expect(await clickHarperHighlight(page, 'an')).toBe(true);
			await page.getByRole('radio', { name: '4 out of 5' }).click();
			await expect(field).toHaveValue(excerpt);
			await field.fill(text);
			await send.click();
			await expect(page.locator('.harper-feedback').getByRole('status')).toHaveText(
				'Feedback sent. Thank you!',
			);
			await page.keyboard.press('Escape');
		}
		expect(await contexts()).toEqual([excerpt, 'an test', null]);
	},
);

test('Keeps manual lint reports available in the toolbar popup', async ({
	browserName,
	context,
	page,
}) => {
	test.skip(
		browserName === 'firefox',
		'Firefox does not expose the extension background URL in the fixture.',
	);
	await openExtensionPage(context, page, 'popup.html');
	await page.getByText("Let's start writing").click();
	await page.getByRole('button', { name: 'Report a lint' }).click();
	await expect(page.getByRole('heading', { name: 'Report Problematic Lint' })).toBeVisible();
});
