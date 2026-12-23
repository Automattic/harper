import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { crx } from '@crxjs/vite-plugin';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import path from 'path';
import copy from 'rollup-plugin-copy';
import sveltePreprocess from 'svelte-preprocess';
import { defineConfig, loadEnv, type PluginOption, type UserConfig } from 'vite';
import { type AnalyticsConfig, parseAnalyticsConfig } from './analytics';
import analytics from './analytics.json' with { type: 'json' };
import manifest from './src/manifest';

const directory = fileURLToPath(new URL('.', import.meta.url));

/** Identify the source checkout. This does not include uncommitted changes. */
function readBuildCommit(): string {
	return execFileSync('git', ['rev-parse', '--verify', 'HEAD'], {
		cwd: directory,
		encoding: 'utf8',
	}).trim();
}

export default defineConfig(({ mode }) => {
	const env = loadEnv(mode, process.cwd(), '');
	const config = extensionConfig(
		mode,
		env.TARGET_BROWSER ?? 'chrome',
		parseAnalyticsConfig(analytics),
	);

	// Only the primary build prepares public/wasm. Parallel test builds share it read-only.
	return {
		...config,
		plugins: [
			copy({
				hook: 'buildStart',
				targets: [
					{
						src: '../harper.js/dist/harper_wasm_bg.wasm',
						dest: './public/wasm',
					},
				],
			}) as unknown as PluginOption,
			...(config.plugins ?? []),
		],
	};
});

/** Use the same build for released extensions and deterministic browser test fixtures. */
export function extensionConfig(
	mode: string,
	browser: string,
	{ starRatingOdds }: AnalyticsConfig,
): UserConfig {
	if (browser !== 'chrome' && browser !== 'firefox') {
		throw new Error('UNSUPPORTED BROWSER TYPE');
	}

	console.log(`Building for ${browser}`);

	const production = mode === 'production';

	return {
		define: {
			__STAR_RATING_ODDS__: JSON.stringify(starRatingOdds),
			__SUGGESTION_FEEDBACK_COMMIT__: JSON.stringify(starRatingOdds > 0 ? readBuildCommit() : null),
		},
		build: {
			minify: false,
			outDir: 'build',
			rollupOptions: {
				output: {
					chunkFileNames: 'assets/chunk-[hash].js',
				},
			},
		},
		plugins: [
			tailwindcss(),
			crx({ manifest, browser }) as unknown as PluginOption,
			svelte({
				compilerOptions: {
					dev: !production,
				},
				preprocess: sveltePreprocess(),
			}),
		],
		resolve: {
			alias: {
				'@': path.resolve(directory, 'src'),
			},
		},
		legacy: {
			skipWebSocketTokenCheck: true,
		},
	};
}
