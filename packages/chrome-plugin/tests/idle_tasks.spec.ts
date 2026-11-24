import { mock } from 'node:test';
import { expect, test } from '@playwright/test';
import { createIdleTaskScheduler } from '../src/background/idleTasks';

test.beforeEach(() => mock.timers.enable({ apis: ['setTimeout'] }));
test.afterEach(() => mock.timers.reset());

test('waits for idle and resets the interval on activity', async () => {
	let calls = 0;
	const scheduler = createIdleTaskScheduler(async () => {
		calls += 1;
		return false;
	});
	scheduler.schedule();
	mock.timers.tick(999);
	expect(calls).toBe(0);
	scheduler.schedule();
	mock.timers.tick(999);
	expect(calls).toBe(0);
	mock.timers.tick(1);
	await Promise.resolve();
	expect(calls).toBe(1);
	mock.timers.tick(5000);
	expect(calls).toBe(1);
});

test('yields for an idle interval between queued rewrites', async () => {
	let calls = 0;
	const scheduler = createIdleTaskScheduler(async () => ++calls < 2);
	scheduler.schedule();
	mock.timers.tick(1000);
	await Promise.resolve();
	expect(calls).toBe(1);
	mock.timers.tick(999);
	expect(calls).toBe(1);
	mock.timers.tick(1);
	await Promise.resolve();
	expect(calls).toBe(2);
	mock.timers.tick(1000);
	expect(calls).toBe(2);
});

test('cancellation discards scheduled work', () => {
	let calls = 0;
	const scheduler = createIdleTaskScheduler(async () => {
		calls += 1;
		return false;
	});
	scheduler.schedule();
	scheduler.cancel();
	mock.timers.tick(1000);
	expect(calls).toBe(0);
});

test('does not overlap calls or reschedule after cancellation during a task', async () => {
	let finish: (more: boolean) => void = () => {};
	let calls = 0;
	const scheduler = createIdleTaskScheduler(() => {
		calls += 1;
		return new Promise<boolean>((resolve) => {
			finish = resolve;
		});
	});
	scheduler.schedule();
	mock.timers.tick(1000);
	scheduler.schedule();
	mock.timers.tick(1000);
	expect(calls).toBe(1);
	scheduler.cancel();
	finish(true);
	await Promise.resolve();
	mock.timers.tick(5000);
	expect(calls).toBe(1);
});

test('a failed task does not enter an immediate retry loop', async () => {
	const errors = mock.method(console, 'error', () => {});
	let calls = 0;
	try {
		const scheduler = createIdleTaskScheduler(async () => {
			calls += 1;
			throw new Error('Inference failed');
		});
		scheduler.schedule();
		mock.timers.tick(1000);
		await Promise.resolve();
		mock.timers.tick(5000);
		expect(calls).toBe(1);
		expect(errors.mock.callCount()).toBe(1);
	} finally {
		errors.mock.restore();
	}
});
