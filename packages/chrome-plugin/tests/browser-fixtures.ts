import { test as base } from '@playwright/test';
import { withXvfb } from './xvfb';

export const test = base.extend({
	launchOptions: [
		async ({ launchOptions }, use, { project }) => {
			const headless = project.use.headless ?? launchOptions.headless ?? true;
			if (process.platform !== 'linux' || headless) {
				await use(launchOptions);
				return;
			}

			const { WAYLAND_DISPLAY: _, ...env } = launchOptions.env ?? process.env;
			await withXvfb((display) =>
				use({ ...launchOptions, env: { ...env, ...display, XDG_SESSION_TYPE: 'x11' } }),
			);
		},
		{ scope: 'worker' },
	],
});

export { expect } from '@playwright/test';
