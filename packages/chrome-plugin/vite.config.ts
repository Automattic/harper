import { execFileSync } from 'node:child_process';
import { crx } from '@crxjs/vite-plugin';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import path from 'path';
import copy from 'rollup-plugin-copy';
import sveltePreprocess from 'svelte-preprocess';
import { type ConfigEnv, loadEnv, type PluginOption, type UserConfig } from 'vite';
import analytics from './analytics.json' with { type: 'json' };
import manifest from './src/manifest';

/** Identify the source checkout. This does not include uncommitted changes. */
function readBuildCommit(): string {
	return execFileSync('git', ['rev-parse', '--verify', 'HEAD'], {
		cwd: import.meta.dirname,
		encoding: 'utf8',
	}).trim();
}

/** Reject missing or unexpected settings rather than silently changing what a build collects. */
export function parseAnalyticsConfig(value: unknown) {
	if (
		typeof value !== 'object' ||
		value === null ||
		Object.keys(value).length !== 3 ||
		!('starRatingOdds' in value) ||
		typeof value.starRatingOdds !== 'number' ||
		!Number.isFinite(value.starRatingOdds) ||
		value.starRatingOdds < 0 ||
		value.starRatingOdds > 1 ||
		!('suggestionActionsEnabled' in value) ||
		typeof value.suggestionActionsEnabled !== 'boolean' ||
		!('includeContext' in value) ||
		typeof value.includeContext !== 'boolean'
	) {
		throw new Error(
			'analytics.json must contain only starRatingOdds (0 to 1) and boolean flags suggestionActionsEnabled and includeContext.',
		);
	}
	return {
		starRatingOdds: value.starRatingOdds,
		suggestionActionsEnabled: value.suggestionActionsEnabled,
		includeContext: value.includeContext,
	};
}

/** Browser test builds share the primary build's WASM file and override the analytics settings. */
export default function config(
	{ mode }: Pick<ConfigEnv, 'mode'>,
	fixture?: {
		browser: string;
		starRatingOdds: number;
		suggestionActionsEnabled?: boolean;
		includeContext?: boolean;
	},
): UserConfig {
	const browser = fixture?.browser ?? loadEnv(mode, process.cwd(), '').TARGET_BROWSER ?? 'chrome';
	const settings = fixture
		? {
				starRatingOdds: fixture.starRatingOdds,
				suggestionActionsEnabled: fixture.suggestionActionsEnabled ?? false,
				includeContext: fixture.includeContext ?? false,
			}
		: parseAnalyticsConfig(analytics);
	if (browser !== 'chrome' && browser !== 'firefox') {
		throw new Error('UNSUPPORTED BROWSER TYPE');
	}

	console.log(`Building for ${browser}`);

	const production = mode === 'production';

	return {
		define: {
			__SUGGESTION_FEEDBACK__: JSON.stringify(
				settings.starRatingOdds > 0 || settings.suggestionActionsEnabled
					? { ...settings, commit: readBuildCommit() }
					: null,
			),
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
			!fixture &&
				(copy({
					hook: 'buildStart',
					targets: [
						{
							src: '../harper.js/dist/harper_wasm_bg.wasm',
							dest: './public/wasm',
						},
					],
				}) as unknown as PluginOption),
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
				'@': path.resolve(import.meta.dirname, 'src'),
			},
		},
		legacy: {
			skipWebSocketTokenCheck: true,
		},
	};
}
