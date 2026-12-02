import type { Linter } from 'harper.js';
import { mount, unmount } from 'svelte';
import Editor from './Editor.svelte';
import type { EditorFontFamily, EditorFontSize } from './editorDisplay.js';

export type { EditorFontFamily, EditorFontSize };

/** What the editor needs to start. These are the props of the `Editor` component. */
export type EditorOptions = {
	/** Checks the text. The caller creates it, and disposes of it when done. */
	linter: Linter;
	/** The text the editor opens with. */
	content?: string;
	defaultFontFamily?: EditorFontFamily;
	defaultFontSize?: EditorFontSize;
	/** Called with the whole text each time it changes. */
	onChange?: (text: string) => void;
	/** Called once, when the editor can be typed in. */
	onReady?: () => void;
};

export type MountedEditor = {
	/** Remove the editor from the page. */
	destroy: () => Promise<void>;
};

/**
 * Put the editor inside `target` on a page that is not a Svelte app.
 *
 * Svelte's runtime is part of this entry point. Compiled components only run
 * against the Svelte version that compiled them, so a page that brought its
 * own copy of Svelte would have to match ours exactly.
 */
export function mountEditor(target: HTMLElement, options: EditorOptions): MountedEditor {
	const editor = mount(Editor, { target, props: options });

	return { destroy: () => unmount(editor) };
}
