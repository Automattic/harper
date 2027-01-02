import { expect, test } from './fixtures';
import { getHarperHighlights, replaceEditorContent } from './testUtils';

test('Shows a highlight when scrolling its text into view in a single-line input', async ({
	page,
}) => {
	await page.goto('http://localhost:8081/scrolled_input.html');

	const input = page.getByRole('textbox');
	const text = 'This is a long sentence in a short field, and here is an test near the end of it.';
	await replaceEditorContent(input, text);
	await input.press(process.platform === 'darwin' ? 'Meta+ArrowRight' : 'End');
	await expect
		.poll(() => input.evaluate((field: HTMLInputElement) => field.scrollLeft))
		.toBeGreaterThan(0);

	const highlights = getHarperHighlights(page);
	await expect(highlights).toHaveCount(1, { timeout: 24000 });
	await input.press(process.platform === 'darwin' ? 'Meta+ArrowLeft' : 'Home');
	await expect(highlights).toHaveCount(0);
});
