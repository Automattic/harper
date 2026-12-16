import { mount, unmount } from 'svelte';
import { type Readable, readable } from 'svelte/store';
import styles from './style.css?url';
import { THEME_CONTEXT, type Theme } from './theme';
import WeirStudio from './WeirStudio.svelte';

export type WeirStudioOptions = {
	/**
	 * The address of an endpoint that answers the studio's requests to a language model
	 * (`src/generate/endpoint.ts` says how). With it, the studio offers to generate a
	 * Weirpack from the author's writing. Without it, the studio never mentions the idea.
	 */
	inferenceUrl?: string;
};

export type MountedWeirStudio = {
	/** Remove the studio from the page. */
	destroy: () => Promise<void>;
};

let stylesLoaded: Promise<void> | null = null;

function loadStyles(): Promise<void> {
	stylesLoaded ??= new Promise((resolve, reject) => {
		const link = document.createElement('link');
		link.rel = 'stylesheet';
		link.href = styles;
		link.onload = () => resolve();
		link.onerror = () => reject(new Error(`Could not load ${styles}`));
		document.head.append(link);
	});

	return stylesLoaded;
}

/**
 * The theme of the page the studio is on.
 *
 * The page decides: it marks dark mode with a `dark` class on its root element, as the
 * Tailwind `dark:` variant expects, and may change it at any time.
 */
function pageTheme(): Readable<Theme> {
	const root = document.documentElement;
	const current = (): Theme => (root.classList.contains('dark') ? 'dark' : 'light');

	return readable<Theme>(current(), (set) => {
		set(current());

		const observer = new MutationObserver(() => set(current()));
		observer.observe(root, { attributes: true, attributeFilter: ['class'] });

		return () => observer.disconnect();
	});
}

/**
 * Put Weir Studio inside `target`.
 *
 * The page needs nothing else: this module brings the studio, its styles, the code
 * editor and the grammar engine. The studio is as large as the window, and its
 * stylesheet resets every element and styles the body. So it wants a document of its
 * own.
 *
 * `target` is left as it is until the styles have loaded, so whatever it shows
 * meanwhile stays in place if loading fails. The studio then appears at once, and says
 * itself that the code editor and the engine are still on their way.
 */
export async function mountWeirStudio(
	target: HTMLElement,
	options: WeirStudioOptions = {},
): Promise<MountedWeirStudio> {
	await loadStyles();

	target.replaceChildren();
	const studio = mount(WeirStudio, {
		target,
		props: { inferenceUrl: options.inferenceUrl },
		context: new Map([[THEME_CONTEXT, pageTheme()]]),
	});

	return { destroy: () => unmount(studio) };
}
