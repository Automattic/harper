import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

// Builds `harper-editor/standalone`, the entry point for pages that are not Svelte apps.
// Unlike `vite.config.ts`, Svelte is bundled in here. Only `harper.js` is left for the
// page to provide, so that the page decides which engine version and binary it loads.
export default defineConfig({
	plugins: [tailwindcss(), svelte()],
	build: {
		// `vite.config.ts` runs first and has already written the Svelte entry point to `dist`.
		emptyOutDir: false,
		lib: {
			entry: { standalone: resolve(import.meta.dirname, 'src/lib/standalone-bundle.ts') },
			formats: ['es'],
			cssFileName: 'harper-editor',
		},
		rolldownOptions: {
			external: [/^harper\.js(\/.*)?$/],
			output: {
				assetFileNames: (assetInfo) =>
					assetInfo.names.includes('harper-editor.css')
						? 'harper-editor.css'
						: 'assets/[name]-[hash][extname]',
				chunkFileNames: 'standalone-chunks/[name]-[hash].js',
				entryFileNames: '[name].js',
			},
		},
	},
});
