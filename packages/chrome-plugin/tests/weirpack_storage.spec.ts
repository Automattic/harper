import { packWeirpackFiles } from 'harper.js';
import { expect, test } from './fixtures';
import { openExtensionPage } from './testUtils';

// Pad the ZIP before its central directory to exercise staged transfer without a large model.
function archive(name: string, padding: number) {
	const manifest = {
		name,
		author: 'Test',
		version: '1',
		description: 'Storage test',
		license: 'MIT',
	};
	const zip = Buffer.from(
		packWeirpackFiles(
			new Map([
				['manifest.json', JSON.stringify(manifest)],
				[
					`${name}.weir`,
					'expr main banana\nlet message "Storage test."\nlet description "Storage test."\nlet kind "Style"\nlet becomes "apple"',
				],
			]),
		),
	);
	const directory = zip.readUInt32LE(zip.length - 6);
	zip.writeUInt32LE(directory + padding, zip.length - 6);
	return Buffer.concat([
		zip.subarray(0, directory),
		Buffer.alloc(padding),
		zip.subarray(directory),
	]);
}

test('stores only metadata in local storage and reloads installed rules from blobs', async ({
	context,
	page,
	browserName,
}) => {
	test.skip(browserName !== 'chromium', 'Requires access to the extension options page.');
	await openExtensionPage(context, page, 'options.html');
	await page.evaluate(() =>
		chrome.storage.local.set({
			weirpacks: [{ bytesBase64: 'obsolete' }],
			weirpackMetadata: [{ id: 'obsolete' }],
			storageTest: true,
		}),
	);
	const session = await context.newCDPSession(page);
	await session.send('ServiceWorker.enable');
	await session.send('ServiceWorker.stopAllWorkers');
	await page.reload();
	await expect
		.poll(() =>
			page.evaluate(() =>
				chrome.storage.local.get(['storageTest', 'weirpacks', 'weirpackMetadata']),
			),
		)
		.toEqual({ storageTest: true });

	const installed = () =>
		page.evaluate(async () => {
			const db = await new Promise<IDBDatabase>((resolve, reject) => {
				const req = indexedDB.open('harper-weirpack-transfer');
				req.onsuccess = () => resolve(req.result);
				req.onerror = () => reject(req.error);
			});
			try {
				const req = db.transaction('installed').objectStore('installed').getAll();
				return await new Promise<number[]>((resolve, reject) => {
					req.onsuccess = () =>
						resolve(req.result.map((blob) => (blob instanceof Blob ? blob.size : -1)));
					req.onerror = () => reject(req.error);
				});
			} finally {
				db.close();
			}
		});
	const sizes = [];
	for (const [name, padding] of [
		['InlineRule', 0],
		['StagedRule', 2 ** 20],
	] as const) {
		const buffer = archive(name, padding);
		sizes.push(buffer.length);
		await page
			.locator('input[type=file]')
			.setInputFiles({ name: `${name}.weirpack`, mimeType: 'application/octet-stream', buffer });
		await expect(page.getByRole('button', { name: `Remove ${name}` })).toBeVisible();
	}
	expect((await installed()).sort((a, b) => a - b)).toEqual(sizes);
	const local = await page.evaluate(() => chrome.storage.local.get('installedWeirpackMetadata'));
	for (const meta of local.installedWeirpackMetadata)
		expect(Object.keys(meta).sort()).toEqual(['filename', 'id', 'installedAt', 'name', 'version']);
	await page.getByRole('button', { name: 'Remove InlineRule' }).click();
	await expect(page.getByRole('button', { name: 'Remove InlineRule' })).toHaveCount(0);
	expect(await installed()).toEqual([sizes[1]]);
	// Removing one pack reconstructs the linter from the remaining installed blobs.
	const rules = await page.evaluate(
		async () => (await chrome.runtime.sendMessage({ kind: 'getLintDescriptions' })).descriptions,
	);
	expect(rules).toHaveProperty('StagedRule');
	expect(rules).not.toHaveProperty('InlineRule');
	await page.getByRole('button', { name: 'Remove StagedRule' }).click();
	await expect(page.getByRole('button', { name: 'Remove StagedRule' })).toHaveCount(0);
	expect(await installed()).toEqual([]);
});
