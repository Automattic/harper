import { expect, test } from './fixtures';

test('checks the Hermes composer without checking unrelated spellcheck-disabled editors', async ({
	page,
}) => {
	const url = 'http://localhost:8081/hermes-fixture';
	await page.route(url, (route) =>
		route.fulfill({
			contentType: 'text/html',
			body: `<!doctype html>
				<style>[contenteditable] { padding: 8px; }</style>
				<div data-slot="composer-surface">
					<div id="composer" data-slot="composer-rich-input" role="textbox" contenteditable="true" spellcheck="false"></div>
					<div id="unrelated" role="textbox" contenteditable="true" spellcheck="false"></div>
				</div>`,
		}),
	);
	await page.goto(url);
	await page.bringToFront();

	const composer = page.locator('#composer');
	const sentence = 'This is an test.';
	await page.locator('#unrelated').fill(sentence);
	await composer.fill(sentence);

	const highlight = page.locator('#harper-highlight[data-problem-text="an"]');
	await expect(highlight).toHaveCount(1);
	await expect(highlight).toBeVisible();
	const highlightBox = await highlight.boundingBox();
	const composerBox = await composer.boundingBox();
	if (!highlightBox || !composerBox) throw new Error('Expected a visible composer and highlight');
	const highlightCenterY = highlightBox.y + highlightBox.height / 2;
	expect(highlightCenterY).toBeGreaterThanOrEqual(composerBox.y);
	expect(highlightCenterY).toBeLessThan(composerBox.y + composerBox.height);
});
