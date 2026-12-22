import { expect, test } from './fixtures';
import { clickHarperHighlight, getTextarea, replaceEditorContent } from './testUtils';

const pageUrl = 'http://localhost:8081/simple_textarea.html';

test('Rates suggestions by keyboard and keeps the comment until cancel or close', async ({
	page,
}) => {
	await page.setViewportSize({ width: 800, height: 680 });
	await page.emulateMedia({ colorScheme: 'light' });
	await page.goto(pageUrl);
	const editor = getTextarea(page);
	await replaceEditorContent(editor, 'This is an test.');
	expect(await clickHarperHighlight(page)).toBe(true);

	const rating = page.getByRole('radiogroup', { name: 'How helpful was this suggestion?' });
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
	await expect(page.getByRole('button', { name: 'Send', exact: true })).toBeDisabled();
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
});

test('Uses a compact panel that fits the viewport and skips motion when requested', async ({
	page,
}) => {
	await page.setViewportSize({ width: 380, height: 520 });
	await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
	await page.goto(pageUrl);
	await replaceEditorContent(getTextarea(page), 'This is an test.');
	expect(await clickHarperHighlight(page)).toBe(true);
	await page.getByRole('radio', { name: '5 out of 5' }).click();

	const flyout = page.locator('.harper-flyout');
	await expect(flyout).toHaveCSS('width', '190px');
	await expect(page.locator('.harper-feedback-more')).toHaveCSS('animation-name', 'none');
	await expect
		.poll(() => flyout.evaluate((panel) => panel.scrollHeight <= panel.clientHeight))
		.toBe(true);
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

	await page.setViewportSize({ width: 640, height: 680 });
	await expect(flyout).toHaveCSS('width', '246px');
	await expect(page.getByRole('radio', { name: '5 out of 5' })).toBeChecked();
});

test('Keeps manual lint reports available in the toolbar popup', async ({
	browserName,
	context,
	page,
}) => {
	test.skip(
		browserName === 'firefox',
		'Firefox does not expose the extension background URL in the fixture.',
	);
	const background = context.serviceWorkers()[0] ?? (await context.waitForEvent('serviceworker'));
	await page.goto(new URL('/popup.html', background.url()).href);
	await page.getByText("Let's start writing").click();
	await page.getByRole('button', { name: 'Report a lint' }).click();
	await expect(page.getByRole('heading', { name: 'Report Problematic Lint' })).toBeVisible();
});
