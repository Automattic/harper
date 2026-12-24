import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

export default {
	preprocess: vitePreprocess(),
	// Component styles travel inside the script: nothing would load a stylesheet for them.
	compilerOptions: { css: 'injected' },
};
