import { EditorView } from '@codemirror/view';
import { expect, test, vi } from 'vitest';
import { canApplySuggestionFromVisibleTooltip, linter } from './lint';

test('canApplySuggestionFromVisibleTooltip handles null tooltip entries', () => {
	const mockView = {
		state: {
			field: () => ({
				commandTooltip: null,
				diagnostics: {
					between: () => {},
				},
			}),
			facet: () => [null],
		},
	} as unknown as EditorView;

	expect(() => canApplySuggestionFromVisibleTooltip(mockView, 1)).not.toThrow();
	expect(canApplySuggestionFromVisibleTooltip(mockView, 1)).toBe(false);
});

test('Destroying a lint view cancels its timer in the editor window', () => {
	const host = new EditorView();
	const frame = host.dom.ownerDocument.createElement('iframe');
	host.dom.ownerDocument.body.append(frame);
	try {
		const win = frame.contentWindow!;
		const schedule = vi.spyOn(win, 'setTimeout');
		const clear = vi.spyOn(win, 'clearTimeout');
		const view = new EditorView({
			parent: win.document.body,
			extensions: [linter(() => [], { delay: 1234 })],
		});
		view.destroy();
		const call = schedule.mock.calls.findIndex(([, delay]) => delay === 1234);
		expect(call).toBeGreaterThanOrEqual(0);
		expect(clear).toHaveBeenCalledWith(schedule.mock.results[call].value);
	} finally {
		vi.restoreAllMocks();
		frame.remove();
		host.destroy();
	}
});
