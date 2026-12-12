import { expect, test } from './fixtures';
import { getHarperHighlights } from './testUtils';

const origin = 'http://localhost:8081';

test('Checks a text taller than the window scrolled to its middle.', async ({ context, page }) => {
	const url = `${origin}/harper-tall-editable`;
	const lines = Array.from({ length: 400 }, () => 'This is an test of the checker.').join('<br>');
	await context.route(url, (route) =>
		route.fulfill({
			contentType: 'text/html; charset=utf-8',
			body: `<!doctype html><html><head><meta charset="utf-8"><title>Tall</title></head><body><div contenteditable="true"><p>${lines}</p></div><script>window.scrollTo(0, document.body.scrollHeight / 2);</script></body></html>`,
		}),
	);
	await page.goto(url);

	// Neither the top nor the bottom edge of the paragraph is on screen.
	const edges = await page.evaluate(() => {
		const rect = document.querySelector('p')!.getBoundingClientRect();
		return { top: rect.top, bottom: rect.bottom, height: window.innerHeight };
	});
	expect(edges.top).toBeLessThan(0);
	expect(edges.bottom).toBeGreaterThan(edges.height);

	await expect(getHarperHighlights(page).first()).toBeAttached({ timeout: 24000 });
});
