import { setTimeout as delay } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import type { Diagnostic, Extension } from 'vscode';

import {
	DiagnosticSeverity,
	extensions,
	languages,
	Position,
	Range,
	Uri,
	window,
	workspace,
} from 'vscode';

export async function closeAll(): Promise<void> {
	for (const tabGroup of window.tabGroups.all) {
		await window.tabGroups.close(tabGroup);
	}
}

export async function activateHarper(): Promise<Extension<void>> {
	const harper = extensions.getExtension('elijah-potter.harper')!;

	if (!harper.isActive) {
		await harper.activate();
	}

	return harper;
}

export function getUri(...pathSegments: string[]): Uri {
	return Uri.joinPath(Uri.file(workspace.workspaceFolders![0].uri.path), ...pathSegments);
}

export async function openUri(uri: Uri): Promise<void> {
	await window.showTextDocument(await workspace.openTextDocument(uri));
}

export async function openUntitled(text: string): Promise<Uri> {
	const document = await workspace.openTextDocument();
	const editor = await window.showTextDocument(document);
	await editor.edit((editBuilder) => editBuilder.insert(new Position(0, 0), text));
	return document.uri;
}

export async function setTextDocumentLanguage(uri: Uri, languageId: string): Promise<void> {
	const document = await workspace.openTextDocument(uri);
	await languages.setTextDocumentLanguage(document, languageId);
}

export function createExpectedDiagnostics(
	...data: { message: string; range: Range; source: string; code: string }[]
): Diagnostic[] {
	return data.map((d) => ({ ...d, severity: DiagnosticSeverity.Information }));
}

export function createRange(
	startRow: number,
	startColumn: number,
	endRow: number,
	endColumn: number,
): Range {
	return new Range(new Position(startRow, startColumn), new Position(endRow, endColumn));
}

let pending = new AbortController();

afterEach(() => {
	pending.abort();
	pending = new AbortController();
});

/** Wait up to four seconds for the exact diagnostics. Cancel the wait on spec teardown. */
export async function expectDiagnostics(uri: Uri, expected: Diagnostic[]): Promise<void> {
	const { signal } = pending;
	const deadline = Date.now() + 4000;
	while (!signal.aborted) {
		const actual: Diagnostic[] = languages
			.getDiagnostics(uri)
			.filter((d) => d.source?.includes('Harper'))
			.map(({ message, range, severity, source, code }) => ({
				message,
				range,
				severity,
				source,
				code,
			}));
		if (isDeepStrictEqual(actual, expected) || Date.now() >= deadline) {
			expect(actual).toEqual(expected);
			return;
		}
		await delay(50, undefined, { signal });
	}
}
