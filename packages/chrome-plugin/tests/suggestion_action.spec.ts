import { execFileSync } from 'node:child_process';
import type { BrowserContext, Page } from '@playwright/test';
import {
	createSuggestionSession,
	SuggestionAction,
} from '../../lint-framework/src/lint/SuggestionAction';
import { withAnalytics } from './analyticsFixture';
import { expect, test } from './fixtures';
import {
	clickHarperHighlight,
	getBackground,
	getTextarea,
	openExtensionPage,
	replaceEditorContent,
} from './testUtils';

const tracking = withAnalytics(0, true);
const trackingWithContext = withAnalytics(0, true, true);
const initial = 'This is an test.';

test.describe.configure({ mode: 'default' });

async function openSuggestion(page: Page) {
	await page.goto('http://localhost:8081/simple_textarea.html');
	await replaceEditorContent(getTextarea(page), initial);
	expect(await clickHarperHighlight(page)).toBe(true);
}

async function mockActionPost(context: BrowserContext) {
	const background = await getBackground(context);
	const key = 'harperSuggestionActionRequests';
	type Request = {
		method?: string;
		credentials?: string;
		redirect?: string;
		fields: Record<string, FormDataEntryValue>;
	};
	await background.evaluate((key) => {
		const requests: Request[] = [];
		Object.assign(globalThis, { [key]: requests });
		const original = globalThis.fetch;
		globalThis.fetch = async (input, init) => {
			if (String(input) !== 'https://writewithharper.com/api/suggestion-action') {
				return original(input, init);
			}
			if (!(init?.body instanceof FormData)) throw new Error('Expected a form body');
			requests.push({
				method: init.method,
				credentials: init.credentials,
				redirect: init.redirect,
				fields: Object.fromEntries(init.body),
			});
			// Failed delivery must not affect the editor or trigger a second request.
			return new Response(null, { status: 503 });
		};
	}, key);
	return () =>
		background.evaluate((key) => (globalThis as unknown as Record<string, Request[]>)[key], key);
}

const outcomes: [
	label: string,
	action: SuggestionAction,
	perform: (page: Page) => Promise<void>,
][] = [
	['click apply', SuggestionAction.Applied, (page) => page.locator('.harper-row').first().click()],
	[
		'keyboard apply',
		SuggestionAction.Applied,
		(page) => page.locator('.harper-row').first().press('Enter'),
	],
	[
		'dismiss',
		SuggestionAction.Dismissed,
		(page) => page.getByRole('button', { name: 'Dismiss', exact: true }).click(),
	],
	['close', SuggestionAction.Ignored, (page) => page.keyboard.press('Escape')],
];

for (const [label, action, perform] of outcomes) {
	tracking(`Reports only ${action} for ${label}`, async ({ browserName, context, page }) => {
		test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
		const requests = await mockActionPost(context);
		await openSuggestion(page);
		const popup = page.locator('.harper-popup');
		await expect(page.locator('.harper-feedback')).toHaveCount(0);
		await page.setViewportSize({ width: 700, height: 640 });
		expect(await requests()).toEqual([]);

		await perform(page);

		await expect(popup).toBeHidden();
		await page.keyboard.press('Escape');
		await page.mouse.click(1, 1);
		await expect(getTextarea(page)).toHaveValue(
			action === SuggestionAction.Applied ? 'This is a test.' : initial,
		);
		await expect.poll(requests).toEqual([
			{
				method: 'POST',
				credentials: 'omit',
				redirect: 'error',
				fields: {
					rule_id: 'AnA',
					action,
					commit_hash: execFileSync('git', ['rev-parse', '--verify', 'HEAD'], {
						encoding: 'utf8',
					}).trim(),
					weirpack_hashes: '[]',
				},
			},
		]);
	});
}

trackingWithContext(
	'Sends the original excerpt for applied and ignored suggestions when context is enabled',
	async ({ browserName, context, page }) => {
		test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
		const requests = await mockActionPost(context);
		await openSuggestion(page);
		await page.locator('.harper-row').first().click();
		await expect(getTextarea(page)).toHaveValue('This is a test.');
		await expect
			.poll(async () => (await requests())[0]?.fields)
			.toMatchObject({
				action: 'applied',
				context: initial,
			});

		await openSuggestion(page);
		await page.keyboard.press('Escape');
		await expect
			.poll(async () => (await requests())[1]?.fields)
			.toMatchObject({
				action: 'ignored',
				context: initial,
			});
	},
);

tracking(
	'Drops context from a request when the build switch is off',
	async ({ browserName, context, page }) => {
		test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
		const requests = await mockActionPost(context);
		await openExtensionPage(context, page, 'popup.html');
		await page.evaluate(() =>
			chrome.runtime.sendMessage({
				kind: 'submitSuggestionAction',
				ruleId: 'AnA',
				action: 'ignored',
				context: 'editor text',
			}),
		);
		expect(await requests()).toHaveLength(1);
		expect((await requests())[0].fields).not.toHaveProperty('context');
	},
);

test('Does not report suggestion actions in the default build', async ({
	browserName,
	context,
	page,
}) => {
	test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
	const requests = await mockActionPost(context);
	await openSuggestion(page);
	await page.keyboard.press('Escape');
	await expect(page.locator('.harper-popup')).toBeHidden();
	await openExtensionPage(context, page, 'popup.html');
	const response = await page.evaluate(() =>
		chrome.runtime.sendMessage({
			kind: 'submitSuggestionAction',
			ruleId: 'AnA',
			action: 'applied',
		}),
	);
	expect(response).toEqual({ kind: 'submitSuggestionAction', success: false });
	expect(await requests()).toEqual([]);
});

tracking(
	'Rejects an unknown action without sending a request',
	async ({ browserName, context, page }) => {
		test.skip(browserName === 'firefox', 'Requires a Chromium service worker to mock fetch.');
		const requests = await mockActionPost(context);
		await openExtensionPage(context, page, 'popup.html');
		const response = await page.evaluate(() =>
			chrome.runtime.sendMessage({
				kind: 'submitSuggestionAction',
				ruleId: 'AnA',
				action: 'rated',
			}),
		);
		expect(response).toEqual({ kind: 'submitSuggestionAction', success: false });
		expect(await requests()).toEqual([]);
	},
);

test('A concurrent close and repeated action cannot replace the pending outcome', async () => {
	const outcomes: SuggestionAction[] = [];
	const session = createSuggestionSession((outcome) => outcomes.push(outcome));
	const pending = Promise.withResolvers<void>();
	const action = session.run(() => pending.promise, SuggestionAction.Applied);
	session.close();
	expect(session.run(() => {}, SuggestionAction.Dismissed)).toBeUndefined();
	expect(outcomes).toEqual([]);
	pending.resolve();
	await action;
	session.close();
	expect(outcomes).toEqual([SuggestionAction.Applied]);
});

test('Neither a failed edit nor an auxiliary action counts as a passive close', async () => {
	const outcomes: SuggestionAction[] = [];
	for (const [perform, outcome] of [
		[() => false, SuggestionAction.Applied],
		[() => {}, undefined],
	] as const) {
		const session = createSuggestionSession((action) => outcomes.push(action));
		await session.run(perform, outcome);
		session.close();
	}
	expect(outcomes).toEqual([]);
});
