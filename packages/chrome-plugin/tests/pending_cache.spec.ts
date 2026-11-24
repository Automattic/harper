import { mock } from 'node:test';
import { expect, test } from '@playwright/test';
import { SuggestionKind } from 'harper.js';
import ProtocolClient from '../src/ProtocolClient';

const response = (kind: SuggestionKind) => ({
	lints: { Deferred: [{ suggestions: [{ kind, replacement_text: '' }] }] },
});

test.afterEach(() => {
	mock.restoreAll();
	Reflect.deleteProperty(globalThis, 'chrome');
});

test('pending responses expire after idle work can run, while ordinary results stay cached', async () => {
	let now = performance.now();
	mock.method(performance, 'now', () => now);
	let requests = 0;
	Object.defineProperty(globalThis, 'chrome', {
		configurable: true,
		value: {
			runtime: {
				sendMessage: async () => {
					requests += 1;
					return response(SuggestionKind.Pending);
				},
			},
		},
	});
	await ProtocolClient.lint('pending cache test', 'example.com');
	await ProtocolClient.lint('pending cache test', 'example.com');
	expect(requests).toBe(1);
	// LRUCache caches its clock within a timer turn.
	await new Promise((resolve) => setTimeout(resolve, 5));
	now += 2100;
	await ProtocolClient.lint('pending cache test', 'example.com');
	expect(requests).toBe(2);

	mock.method(chrome.runtime, 'sendMessage', async () => {
		requests += 1;
		return response(SuggestionKind.Replace);
	});
	await ProtocolClient.lint('ordinary cache test', 'example.com');
	await new Promise((resolve) => setTimeout(resolve, 5));
	now += 2100;
	await ProtocolClient.lint('ordinary cache test', 'example.com');
	expect(requests).toBe(3);
});

test('a late pending response cannot restore a cache cleared by a configuration change', async () => {
	let finish: (value: ReturnType<typeof response>) => void = () => {};
	let requests = 0;
	Object.defineProperty(globalThis, 'chrome', {
		configurable: true,
		value: {
			runtime: {
				sendMessage: async (request: { kind: string }) => {
					if (request.kind !== 'lint') return {};
					requests += 1;
					if (requests > 1) return response(SuggestionKind.Pending);
					return new Promise((resolve) => {
						finish = resolve;
					});
				},
			},
		},
	});
	const first = ProtocolClient.lint('invalidated cache test', 'example.com');
	await ProtocolClient.setLintConfig({});
	finish(response(SuggestionKind.Pending));
	await first;
	await ProtocolClient.lint('invalidated cache test', 'example.com');
	expect(requests).toBe(2);
});
