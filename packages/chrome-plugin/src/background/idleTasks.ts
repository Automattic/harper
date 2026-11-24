/** Schedule one non-interruptible task after an idle interval.
 * A true result schedules another interval, yielding to messages between tasks.
 * Cancellation prevents rescheduling but cannot interrupt a running task.
 * Service worker suspension can discard the timer; this is best-effort work.
 */
export function createIdleTaskScheduler(task: () => Promise<boolean>, delay = 1000) {
	let timer: ReturnType<typeof setTimeout> | undefined;
	let generation = 0;
	let running = false;

	const cancel = () => {
		clearTimeout(timer);
		timer = undefined;
		generation += 1;
	};

	const schedule = () => {
		cancel();
		const current = generation;
		timer = setTimeout(async () => {
			timer = undefined;
			if (running) {
				schedule();
				return;
			}
			running = true;
			try {
				const more = await task();
				if (more && current === generation) schedule();
			} catch (error) {
				console.error('Background rewrite failed', error);
			} finally {
				running = false;
			}
		}, delay);
	};

	return { schedule, cancel };
}
