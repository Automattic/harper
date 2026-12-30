import { packWeirpackFiles } from 'harper.js';
import { expect, test } from './fixtures';
import { clickHarperHighlight, getTextarea, openExtensionPage } from './testUtils';

test('pending rewrites cannot edit text or close the popup, but other controls remain active', async ({
	context,
	page,
	browserName,
}) => {
	test.skip(browserName !== 'chromium', 'Requires the extension options page.');
	await openExtensionPage(context, page, 'options.html');
	const archive = packWeirpackFiles(
		new Map([
			[
				'manifest.json',
				JSON.stringify({
					name: 'DeferredRewrite',
					author: 'Test',
					version: '1',
					description: 'Deferred rewrite test',
					license: 'MIT',
				}),
			],
			[
				'DeferredRewrite.weir',
				`expr main banana
let message "Rewrite this word."
let description "Test pending rewrites."
let kind "Style"
let strategy "AutoregressiveReplacement"
let becomes "missing"`,
			],
		]),
	);
	await page.locator('input[type=file]').setInputFiles({
		name: 'deferred.weirpack',
		mimeType: 'application/octet-stream',
		buffer: Buffer.from(archive),
	});
	await expect(page.getByRole('button', { name: 'Remove DeferredRewrite' })).toBeVisible();

	await page.goto('http://localhost:8081/simple_textarea.html');
	const editor = getTextarea(page);
	await editor.fill('banana');
	expect(await clickHarperHighlight(page)).toBe(true);
	const pending = page.getByRole('menuitem', { name: 'Generating a rewrite...' });
	await expect(pending).toBeVisible();
	await expect(pending).toHaveAttribute('aria-disabled', 'true');
	// Physical input bypasses Playwright's aria-disabled actionability check.
	const box = await pending.boundingBox();
	if (!box) throw new Error('Missing pending suggestion');
	await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
	await expect(editor).toHaveValue('banana');
	await expect(pending).toBeVisible();
	await pending.focus();
	await page.keyboard.press('Enter');
	await page.keyboard.press('Space');
	await expect(editor).toHaveValue('banana');
	await expect(pending).toBeVisible();

	await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
	await expect(pending).toHaveCount(0);
	await editor.fill('banana bread');
	await expect(editor).toHaveValue('banana bread');

	await openExtensionPage(context, page, 'options.html');
	await page.getByRole('button', { name: 'Remove DeferredRewrite' }).click();
	await expect(page.getByRole('button', { name: 'Remove DeferredRewrite' })).toHaveCount(0);
});
