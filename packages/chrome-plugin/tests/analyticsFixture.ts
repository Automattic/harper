import { rm } from 'node:fs/promises';
import path from 'node:path';
import { build } from 'vite';
import extensionConfig from '../vite.config';
import { test } from './fixtures';

export function withAnalytics(
	starRatingOdds: number,
	suggestionActionsEnabled = false,
	includeContext = false,
) {
	return test.extend({
		pathToExtension: [
			async ({ browserName }, use, worker) => {
				const outDir = path.join(
					worker.project.outputDir,
					`extension-${worker.workerIndex}-${starRatingOdds}-${suggestionActionsEnabled}-${includeContext}`,
				);
				const browser = browserName === 'firefox' ? 'firefox' : 'chrome';
				const config = extensionConfig(
					{ mode: 'production' },
					{
						browser,
						starRatingOdds,
						suggestionActionsEnabled,
						includeContext,
					},
				);
				try {
					await build({
						...config,
						configFile: false,
						logLevel: 'error',
						build: { ...config.build, outDir },
					});
					await use(outDir);
				} finally {
					await rm(outDir, { recursive: true, force: true });
				}
			},
			{ scope: 'worker' },
		],
	});
}
