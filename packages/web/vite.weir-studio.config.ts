import { resolve } from 'node:path';
import { svelte, vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

// Builds Weir Studio as plain files a web page can load with one `import()`: the studio,
// Svelte, the code editor, `harper.js` and its WebAssembly binary. Every address inside
// the build is relative, so the folder works wherever it is hosted.
//
// The studio's components are the ones the site's own `/weir/studio` page uses. This
// build takes them without SvelteKit, so they can use `$lib` and nothing else of it.
export default defineConfig({
	base: './',
	// The site's static files are not part of the studio.
	publicDir: false,
	resolve: {
		alias: { $lib: resolve(import.meta.dirname, 'src/lib') },
	},
	plugins: [
		tailwindcss(),
		svelte({
			// The site's Svelte configuration is SvelteKit's.
			configFile: false,
			preprocess: vitePreprocess(),
			// Component styles travel inside the script: nothing would load a stylesheet for them.
			compilerOptions: { css: 'injected' },
		}),
	],
	build: {
		outDir: 'build-weir-studio',
		emptyOutDir: true,
		modulePreload: false,
		rolldownOptions: {
			input: { 'weir-studio': resolve(import.meta.dirname, 'src/embed/weir-studio.ts') },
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
