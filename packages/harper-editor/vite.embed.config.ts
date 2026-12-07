import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

// Builds the editor as plain files a web page can load with one `import()`: the editor,
// Svelte, `harper.js` and its WebAssembly binary. Every address inside the build is
// relative, so the folder works wherever it is hosted.
export default defineConfig({
	base: './',
	// Component styles travel inside the script: nothing would load a stylesheet for them.
	plugins: [tailwindcss(), svelte({ compilerOptions: { css: 'injected' } })],
	build: {
		outDir: 'build/embed',
		emptyOutDir: true,
		modulePreload: false,
		rolldownOptions: {
			input: { editor: resolve(import.meta.dirname, 'src/embed/embed.ts') },
			// The page imports `mountEditor` from the entry file, so its exports must survive.
			preserveEntrySignatures: 'strict',
			output: {
				entryFileNames: '[name].js',
				chunkFileNames: 'chunks/[name]-[hash].js',
				assetFileNames: 'assets/[name]-[hash][extname]',
			},
		},
	},
});
