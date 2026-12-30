import { expect, test } from './fixtures';

test('Google Docs maps a repeated first label to its unique adjacent continuation', async ({
	page,
}) => {
	const url = 'https://docs.google.com/document/d/long-document/edit';
	// A short label (e.g. a formatted word) can occur throughout the document.
	// Searching the entire remaining text for "an" at each "a" makes this quadratic.
	const prefix = `${'a '.repeat(160_000)}\n`;
	const text = `${prefix}a an`;
	await page.route(url, (route) =>
		route.fulfill({
			contentType: 'text/html',
			body: `<div id="harper-google-docs-main-world-bridge" hidden>${text}</div>
				<div class="kix-appview-editor" id="docs-editor">
					<svg><g role="paragraph">
						<rect aria-label="a" width="10" height="16" />
						<rect aria-label="an" x="16" width="20" height="16" />
					</g></svg>
				</div>`,
		}),
	);
	await page.goto(url);
	const target = page.locator('#harper-google-docs-target');
	await expect(target).toHaveText('a an');
	const runs = JSON.parse((await target.getAttribute('data-harper-gdocs-native-runs'))!);
	expect(runs.window).toEqual([prefix.length, text.length]);
});
