import { expect, type Page, test } from '@playwright/test';

async function setup(page: Page) {
	await page.clock.install({ time: new Date('2026-01-01T00:00:00Z') });
	await page.clock.pauseAt(new Date('2026-01-01T00:01:00Z'));
	// Use the built framework without loading the grammar engine. The provider returns no suggestions.
	await page.setContent(`
		<script type="importmap">{"imports":{"harper.js":"data:text/javascript,export const SuggestionKind = {}"}}</script>
		<textarea>Teh cat</textarea>
	`);
	await page.route('https://fixture.test/framework.js', (route) =>
		route.fulfill({
			path: '../lint-framework/dist/index.js',
			headers: { 'Access-Control-Allow-Origin': '*' },
		}),
	);
	return page.evaluateHandle(async (url) => {
		const { LintFramework }: typeof import('lint-framework') = await import(url);
		const calls = { reads: 0, texts: [] as string[] };
		const framework = new LintFramework(
			async (text) => {
				calls.texts.push(text);
				return {};
			},
			{
				getDelay: async () => {
					calls.reads++;
					return 0;
				},
			},
		);
		const target = document.querySelector('textarea')!;
		return { framework, target, calls };
	}, 'https://fixture.test/framework.js');
}

test('idle ticks skip delay reads', async ({ page }) => {
	const state = await setup(page);
	await page.clock.runFor(2000);
	expect(await state.evaluate(({ calls }) => calls)).toEqual({ reads: 0, texts: [] });
});

test('first target resumes linting', async ({ page }) => {
	const state = await setup(page);
	const result = await state.evaluate(async ({ framework, target, calls }) => {
		calls.reads = 0;
		await framework.addTarget(target);
		return calls;
	});
	expect(result).toEqual({ reads: 1, texts: ['Teh cat'] });
});

test('last removal stops delay reads', async ({ page }) => {
	const state = await setup(page);
	await state.evaluate(({ framework, target }) => framework.addTarget(target));
	const before = await state.evaluate(({ calls }) => calls);
	await state.evaluate(({ framework, target }) => framework.removeTarget(target));
	await page.clock.runFor(1000);
	expect(await state.evaluate(({ calls }) => calls)).toEqual(before);
});
