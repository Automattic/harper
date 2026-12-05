import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import selectorParser from 'postcss-selector-parser';
import { defineConfig } from 'vite';

/** The class on the editor's outermost element. */
const EDITOR = 'harper-editor';

/**
 * The element that holds the popup for a problem. It is attached to the page's body, outside
 * the editor. It counts on the reset to take away the padding a browser gives a popover, and
 * the popup inherits the root's defaults through it.
 */
const POPUP = 'harper-render-box';

/** Matches the editor's elements and its popup, adding no specificity. */
const INSIDE_EDITOR = `:where(.${EDITOR}, .${EDITOR} *, ${POPUP})`;

/** Selectors for the document itself, which the editor's stylesheets use as their root. */
const DOCUMENT_ROOTS = new Set(['html', ':root', ':host']);

/** Pseudo-elements that CSS still allows with a single colon. */
const OLD_PSEUDO_ELEMENTS = new Set([':before', ':after', ':first-letter', ':first-line']);

/**
 * Keep the editor's stylesheets from styling the page around the editor.
 *
 * The stylesheets are written for a page that is all Harper's own: Tailwind's reset and
 * utility classes apply to every element, and its variables and base font sit on the
 * document's root. A page that embeds the editor has its own styles, so each rule here
 * is narrowed to the elements of the editor:
 *
 * - What a rule gave to the document's root, it gives to the editor's outermost element
 *   and to its popup, so the variables and inherited defaults still reach all of the editor.
 * - Rules for `body` are dropped, since the page's body is not the editor's to style.
 * - Every other rule only matches inside the editor, or the editor's popup. Ancestors named
 *   in a selector, such as `.dark`, may still be anywhere above it.
 */
function keepStylesInsideEditor() {
	const narrow = selectorParser((selectors) => {
		const forPopup: selectorParser.Selector[] = [];

		selectors.each((selector) => {
			const lastCombinator = selector.nodes.findLastIndex((node) => node.type === 'combinator');
			const subject = selector.nodes.slice(lastCombinator + 1);

			if (subject.some((node) => node.type === 'tag' && node.value === 'body')) {
				selector.remove();
				return;
			}

			const root = subject.find((node) => DOCUMENT_ROOTS.has(node.value ?? ''));

			if (root) {
				const copy = selector.clone();

				copy.at(selector.index(root)).replaceWith(selectorParser.tag({ value: POPUP }));
				forPopup.push(copy);
				root.replaceWith(selectorParser.className({ value: EDITOR }));
				return;
			}

			const inside = selectorParser.pseudo({ value: INSIDE_EDITOR });
			const pseudoElement = subject.find(
				(node) =>
					node.type === 'pseudo' &&
					(node.value.startsWith('::') || OLD_PSEUDO_ELEMENTS.has(node.value)),
			);

			// A pseudo-element has to stay last: `a::before`, never `a::before:where(…)`.
			if (pseudoElement) {
				selector.insertBefore(pseudoElement, inside);
			} else {
				selector.append(inside);
			}
		});

		for (const selector of forPopup) {
			selectors.append(selector);
		}

		// `:root, :host` has become the same selectors twice.
		const seen = new Set<string>();

		selectors.each((selector) => {
			const text = selector.toString().trim();

			if (seen.has(text)) {
				selector.remove();
			} else {
				seen.add(text);
			}
		});
	});

	return {
		postcssPlugin: 'keep-styles-inside-editor',
		Rule(
			rule: {
				selector: string;
				parent?: { type: string; name?: string };
				remove(): void;
			},
			{ result }: { result: { opts: { from?: string } } },
		) {
			// Svelte already limits a component's styles to that component.
			if (result.opts.from?.includes('.svelte')) {
				return;
			}

			const parent = rule.parent;

			// The steps of an animation are not selectors, and a rule nested in another
			// rule is already limited by the rule around it.
			if (
				parent?.type === 'rule' ||
				(parent?.type === 'atrule' && parent.name?.endsWith('keyframes'))
			) {
				return;
			}

			// Each stylesheet passes through here once; this keeps a second pass harmless.
			if (rule.selector.includes(INSIDE_EDITOR)) {
				return;
			}

			const narrowed = narrow.processSync(rule.selector);

			if (narrowed.trim() === '') {
				rule.remove();
			} else {
				rule.selector = narrowed;
			}
		},
	};
}

// Builds the editor as plain files a web page can load with one `import()`: the editor,
// Svelte, `harper.js` and its WebAssembly binary. Every address inside the build is
// relative, so the folder works wherever it is hosted.
export default defineConfig({
	base: './',
	// Component styles travel inside the script: nothing would load a stylesheet for them.
	plugins: [tailwindcss(), svelte({ compilerOptions: { css: 'injected' } })],
	css: {
		postcss: { plugins: [keepStylesInsideEditor()] },
	},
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
