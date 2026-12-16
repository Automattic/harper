import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import { devInference } from './scripts/dev-inference.ts';

// Builds Weir Studio as plain files a web page can load with one `import()`: the studio,
// Svelte, the code editor, `harper.js` and its WebAssembly binary. Every address inside
// the build is relative, so the folder works wherever it is hosted.
export default defineConfig({
	base: './',
	publicDir: false,
	plugins: [tailwindcss(), svelte(), devInference()],
	build: {
		outDir: 'build',
		emptyOutDir: true,
		modulePreload: false,
		rolldownOptions: {
			input: { 'weir-studio': resolve(import.meta.dirname, 'src/weir-studio.ts') },
			// The page imports `mountWeirStudio` from the entry file, so its exports must survive.
			preserveEntrySignatures: 'strict',
			output: {
				entryFileNames: '[name].js',
				chunkFileNames: 'chunks/[name]-[hash].js',
				assetFileNames: 'assets/[name]-[hash][extname]',
			},
		},
	},
});
