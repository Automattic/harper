import type { App, PluginManifest } from 'obsidian';
import { expect, test, vi } from 'vitest';
import HarperPlugin from './index';

vi.mock('./HarperSettingTab', () => ({
	HarperSettingTab: class {
		update() {}
	},
}));

test('Automatic checking and the status bar start with read-only settings', async () => {
	const onLayoutReady = vi.fn<(callback: () => Promise<void>) => void>();
	const app = { workspace: { onLayoutReady, updateOptions: vi.fn() } } as unknown as App;
	const plugin = new HarperPlugin(app, {} as PluginManifest);
	const button = { createSpan: () => ({ setText: vi.fn() }), addEventListener: vi.fn() };
	const addStatusBarItem = vi.fn(() => ({ createSpan: () => button }));
	Object.assign(plugin, {
		app,
		addCommand: vi.fn(),
		addSettingTab: vi.fn(),
		registerView: vi.fn(),
		registerEditorExtension: vi.fn(),
		addStatusBarItem,
		loadData: async () => ({ useWebWorker: true, lintEnabled: true, lintSettings: {} }),
		saveData: vi.fn().mockRejectedValue(new Error('Permission denied')),
	});

	await plugin.onload();
	await onLayoutReady.mock.calls[0][0]();

	expect(plugin.saveData).not.toHaveBeenCalled();
	expect(plugin.state?.hasEditorLinter()).toBe(true);
	expect(addStatusBarItem).toHaveBeenCalledOnce();
});
