import { Buffer } from 'node:buffer';
import { expect, test } from './fixtures';
import { openExtensionPage } from './testUtils';

// Shared Harper.js pass and fail Weirpack fixtures from Linter.test.ts.
const WEIRPACK_PASS_BASE64 =
	'UEsDBBQAAAAIAFR7LFx+V+AhbQAAAIgAAAANAAAAbWFuaWZlc3QuanNvbi2MMQuDMBBG9/yKI3MJdnXrWNBNcE7iaQ9DLlxil+J/l5iO33u876cAtD3Kh0X3oCfMBV5tPqr6omTiWF1nOvNsdMHshVL5m7uakSRZv8PKAjPLjjJQLCjgAjsIbBeKm2kHgTzGjDUe35NW5wVQSwMEFAAAAAgAVHssXLV8hxV2AAAAoQAAABUAAABXZWlycGFja1Rlc3RSdWxlLndlaXJNzrENwzAMBMBeUxDskx0yQMoMQEtvh7BECaKMePwYdorgyz/gH3vrVESNJrEjIWQMKnCXBcQvB4036APtTeJKHS1LRIGNO582wWPXNrQa8eNPbhk0104DPtSWH1/VEvFTPSJnMdTNr2JCrMcu8XXkNuuOxOELUEsBAhQDFAAAAAgAVHssXH5X4CFtAAAAiAAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwECFAMUAAAACABUeyxctXyHFXYAAAChAAAAFQAAAAAAAAAAAAAAgAGYAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyUEsFBgAAAAACAAIAfgAAAEEBAAAAAA==';
const WEIRPACK_FAIL_BASE64 =
	'UEsDBBQAAAAIABtOLVw9tWbJYgAAAH0AAAANAAAAbWFuaWZlc3QuanNvbi3LMQ9AMBCG4d2vuHSWhtVmNNgk5qYOF01J7zCI/07V+H1P3isDUGaXeQ2qAtUhC9Rp5pEODEyrj1boQpfpHZBtoE1++aoeKWzGLnCSzDAacuQnkJdYp8qRRc8Yi7bpVHY/UEsDBBQAAAAIABtOLVylaCfNfgAAALkAAAAVAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyTY5RDsIwDEP/e4oo/3AHDsAnB+g6b0Rr06rJxI7PYICQf6z4WTG21qlEURqi7gohw6nALM4gvhnI76AHpLeYFupoOSYUqJ/5zY6w1KW5VCW+/JFrBk21k8NcdP7gi+hIfBVLyDkq6mpHMCDV/S/xMeQ0yYaRQ3jVv0f+mfAEUEsBAhQDFAAAAAgAG04tXD21ZsliAAAAfQAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwECFAMUAAAACAAbTi1cpWgnzX4AAAC5AAAAFQAAAAAAAAAAAAAAgAGNAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyUEsFBgAAAAACAAIAfgAAAD4BAAAAAA==';

test.describe('Weirpack upload errors', () => {
	test.describe.configure({ mode: 'serial' });
	test.setTimeout(90_000);
	test.skip(
		({ browserName }) => browserName === 'firefox',
		'Firefox MV3 background context is not exposed reliably in playwright-webextext.',
	);

	test('shows the Harper test failure and clears the uploading state', async ({
		context,
		page,
	}) => {
		await openExtensionPage(context, page, 'options.html');
		const browseButton = page.getByRole('button', { name: 'Browse Weirpacks' });
		await expect(browseButton).toBeVisible();

		await page.locator('input[type="file"]').setInputFiles({
			name: 'failing.weirpack',
			mimeType: 'application/zip',
			buffer: Buffer.from(WEIRPACK_FAIL_BASE64, 'base64'),
		});

		await expect(page.getByRole('alert')).toHaveText(
			'This Weirpack has failing tests (1 rule(s) failed) and was not loaded.',
		);
		await expect(page.getByText(/message channel.*closed/i)).toHaveCount(0);
		await expect(browseButton).toBeEnabled();
		await expect(page.getByText('failing.weirpack', { exact: true })).toHaveCount(0);
	});

	test('still uploads a valid Weirpack', async ({ context, page }) => {
		await openExtensionPage(context, page, 'options.html');
		await page.locator('input[type="file"]').setInputFiles({
			name: 'passing.weirpack',
			mimeType: 'application/zip',
			buffer: Buffer.from(WEIRPACK_PASS_BASE64, 'base64'),
		});

		await expect(page.getByText('passing.weirpack', { exact: true })).toBeVisible();
		await expect(page.getByText('Weirpack uploaded.', { exact: true })).toBeAttached();
	});

	test('returns rejected background handlers as serializable error responses', async ({
		context,
		page,
	}) => {
		await openExtensionPage(context, page, 'options.html');

		const response = await page.evaluate(() =>
			chrome.runtime.sendMessage({ kind: 'setActivationKey', key: 'invalid' }),
		);

		expect(response).toEqual({
			kind: 'error',
			message: 'Invalid activation key: invalid',
		});
	});
});
