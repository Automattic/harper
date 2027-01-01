import { fileURLToPath } from 'node:url';
import { playwright } from '@vitest/browser-playwright';
import external from 'rollup-plugin-peer-deps-external';
import svg from 'rollup-plugin-svg-import';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	plugins: [svg({ stringify: true }), external()],
	build: {
		outDir: '.',
		target: 'es6',
		lib: {
			entry: 'src/index.ts',
			formats: ['cjs'],
			fileName: 'main',
		},
		rollupOptions: {
			external: ['obsidian', 'electron'],
			output: {
				inlineDynamicImports: true,
			},
		},
	},
	test: {
		// Obsidian ships types only. Supply the host API for browser tests.
		alias: { obsidian: fileURLToPath(new URL('./src/obsidian.mock.ts', import.meta.url)) },
		retry: process.env.CI ? 5 : 0,
		browser: {
			provider: playwright(),
			enabled: true,
			headless: true,
			screenshotFailures: false,
			instances: [{ browser: 'chromium' }],
		},
	},
});
