import componentStyles from 'components/components.css?url';
import { type BinaryModule, createBinaryModuleFromUrl, type Linter, WorkerLinter } from 'harper.js';
import { slimBinary } from 'harper.js/slimBinary';
import { mount, unmount } from 'svelte';
import Editor from '../lib/Editor.svelte';
import type { EditorFontFamily, EditorFontSize } from '../lib/editorDisplay.js';
import editorStyles from '../lib/styles.css?url';

export type EmbedOptions = {
	/** The text the editor opens with. */
	content?: string;
	defaultFontFamily?: EditorFontFamily;
	defaultFontSize?: EditorFontSize;
	/** Called with the whole text each time it changes. */
	onChange?: (text: string) => void;
};

export type MountedEditor = {
	/** Remove the editor from the page. */
	destroy: () => Promise<void>;
};

/** A worker that fails to start can leave `setup()` waiting forever. */
const ENGINE_TIMEOUT_MS = 30_000;

let linter: Promise<Linter> | null = null;
let stylesLoaded: Promise<void> | null = null;

/**
 * The engine, at an address that costs nothing to load from.
 *
 * The page and the linter's worker each load the engine by its address. Given the file's
 * own address, both would download all of it at the same moment. So the file is fetched
 * once here, and both are pointed at the copy the browser then holds.
 */
async function engineBinary(): Promise<BinaryModule> {
	const response = await fetch(slimBinary.url);

	if (!response.ok) {
		throw new Error(`Could not load the grammar engine (HTTP ${response.status}).`);
	}

	// With this type the browser can compile the copy while it reads it.
	const engine = new Blob([await response.arrayBuffer()], { type: 'application/wasm' });

	return createBinaryModuleFromUrl(URL.createObjectURL(engine), 'slim');
}

function startLinter(binary: BinaryModule): Promise<Linter> {
	return new Promise<Linter>((resolve, reject) => {
		const instance = new WorkerLinter({ binary });
		const timeout = setTimeout(
			() => reject(new Error('The grammar engine did not start in time.')),
			ENGINE_TIMEOUT_MS,
		);

		instance
			.setup()
			.then(() => resolve(instance), reject)
			.finally(() => clearTimeout(timeout));
	});
}

/** Every editor on the page checks its text with the same engine. */
function sharedLinter(): Promise<Linter> {
	linter ??= engineBinary().then(startLinter);

	return linter;
}

function loadStylesheet(href: string): Promise<void> {
	return new Promise((resolve, reject) => {
		const link = document.createElement('link');
		link.rel = 'stylesheet';
		link.href = href;
		link.onload = () => resolve();
		link.onerror = () => reject(new Error(`Could not load ${href}`));
		document.head.append(link);
	});
}

function styles(): Promise<void> {
	stylesLoaded ??= Promise.all([componentStyles, editorStyles].map(loadStylesheet)).then(() => {});

	return stylesLoaded;
}

/**
 * Put a working editor inside `target`.
 *
 * The page needs nothing else: this module brings the editor, its styles and the
 * grammar engine. `target` is left as it is until everything has loaded, so whatever
 * it shows meanwhile stays readable, and stays in place if loading fails.
 */
export async function mountEditor(
	target: HTMLElement,
	options: EmbedOptions = {},
): Promise<MountedEditor> {
	const [engine] = await Promise.all([sharedLinter(), styles()]);

	target.replaceChildren();
	const editor = mount(Editor, { target, props: { ...options, linter: engine } });

	return { destroy: () => unmount(editor) };
}
