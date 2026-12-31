import { randomUUID } from 'node:crypto';
import { rm } from 'node:fs/promises';
import type { Extension, Uri } from 'vscode';

import { ConfigurationTarget, workspace } from 'vscode';

import {
	activateHarper,
	closeAll,
	createExpectedDiagnostics,
	createRange,
	expectDiagnostics,
	getUri,
	openUntitled,
	openUri,
	setTextDocumentLanguage,
} from './helper';

describe('Integration >', () => {
	let harper: Extension<void>;
	let markdownUri: Uri;
	const markdownDiagnostics = createExpectedDiagnostics(
		{
			message: 'Did you mean to repeat this word?',
			range: createRange(2, 39, 2, 48),
			source: 'Harper',
			code: 'RepeatedWords',
		},
		{
			message: 'Did you mean to spell `errorz` this way?',
			range: createRange(2, 26, 2, 32),
			source: 'Harper',
			code: 'SpellCheck',
		},
		{
			message: 'Did you mean to spell `realise` this way?',
			range: createRange(4, 26, 4, 33),
			source: 'Harper',
			code: 'SpellCheck',
		},
	);

	const [repetition, errorz, realise] = markdownDiagnostics;

	beforeAll(async () => {
		await closeAll();
		harper = await activateHarper();
		markdownUri = getUri('integration.md');
		await openUri(markdownUri);
	});

	it('runs', () => {
		expect(harper.isActive).toBe(true);
	});

	it('gives correct diagnostics for files', async () => {
		await expectDiagnostics(markdownUri, markdownDiagnostics);
	});

	it('gives correct diagnostics for untitled', async () => {
		const untitledUri = await openUntitled('Errorz');

		await expectDiagnostics(
			untitledUri,
			createExpectedDiagnostics({
				message: 'Did you mean to spell `Errorz` this way?',
				range: createRange(0, 0, 0, 6),
				source: 'Harper',
				code: 'SpellCheck',
			}),
		);
	});

	it('gives correct diagnostics when language is changed', async () => {
		const untitledUri = await openUntitled('Errorz # Errorz');

		await setTextDocumentLanguage(untitledUri, 'plaintext');
		await expectDiagnostics(
			untitledUri,
			createExpectedDiagnostics(
				{
					message: 'Did you mean to spell `Errorz` this way?',
					range: createRange(0, 0, 0, 6),
					source: 'Harper',
					code: 'SpellCheck',
				},
				{
					message: 'Did you mean to spell `Errorz` this way?',
					range: createRange(0, 9, 0, 15),
					source: 'Harper',
					code: 'SpellCheck',
				},
			),
		);

		await setTextDocumentLanguage(untitledUri, 'shellscript');
		await expectDiagnostics(
			untitledUri,
			createExpectedDiagnostics({
				message: 'Did you mean to spell `Errorz` this way?',
				range: createRange(0, 9, 0, 15),
				source: 'Harper',
				code: 'SpellCheck',
			}),
		);
	});

	it('gives correct diagnostics for the Source Control commit message box', async () => {
		// The Source Control commit box uses the `scminput` language id. Harper
		// should lint it like a git commit message, so the subject line is checked
		// while lines starting with `#` (comments) are ignored.
		const untitledUri = await openUntitled('Errorz\n# Errorz');

		await setTextDocumentLanguage(untitledUri, 'scminput');
		await expectDiagnostics(
			untitledUri,
			createExpectedDiagnostics({
				message: 'Did you mean to spell `Errorz` this way?',
				range: createRange(0, 0, 0, 6),
				source: 'Harper',
				code: 'SpellCheck',
			}),
		);
	});

	it('updates diagnostics on configuration change', async () => {
		const config = workspace.getConfiguration('harper.linters');
		try {
			await config.update('RepeatedWords', false, ConfigurationTarget.Workspace);
			await expectDiagnostics(markdownUri, [errorz, realise]);
		} finally {
			await config.update('RepeatedWords', true, ConfigurationTarget.Workspace);
		}
		await expectDiagnostics(markdownUri, markdownDiagnostics);
	});

	it('accepts British spellings when dialect is set to British', async () => {
		const config = workspace.getConfiguration('harper');
		try {
			await config.update('dialect', 'British', ConfigurationTarget.Workspace);
			await expectDiagnostics(markdownUri, [repetition, errorz]);
		} finally {
			await config.update('dialect', 'American', ConfigurationTarget.Workspace);
		}
		await expectDiagnostics(markdownUri, markdownDiagnostics);
	});

	it('excludes Markdown files when excludePatterns include *.md', async () => {
		const config = workspace.getConfiguration('harper');
		await openUri(markdownUri);
		await expectDiagnostics(markdownUri, markdownDiagnostics);
		try {
			await config.update('excludePatterns', ['*.md'], ConfigurationTarget.Workspace);
			await expectDiagnostics(markdownUri, []);
		} finally {
			await config.update('excludePatterns', [], ConfigurationTarget.Workspace);
		}
		// Switching language sends didClose and didOpen even when VS Code caches the document.
		await setTextDocumentLanguage(markdownUri, 'plaintext');
		await setTextDocumentLanguage(markdownUri, 'markdown');
		await expectDiagnostics(markdownUri, markdownDiagnostics);
	});

	for (const method of ['VS Code', 'external removal']) {
		it(`clears diagnostics after deletion by ${method}`, async () => {
			const uri = getUri(`${randomUUID()}.md`);
			try {
				await workspace.fs.copy(markdownUri, uri);
				await openUri(uri);
				await expectDiagnostics(uri, markdownDiagnostics);
				if (method === 'VS Code') {
					await workspace.fs.delete(uri);
				} else {
					await rm(uri.fsPath);
				}
				await expectDiagnostics(uri, []);
			} finally {
				await rm(uri.fsPath, { force: true });
			}
		});
	}
});
