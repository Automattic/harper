<script lang="ts">
import { Button, Card, CloseIcon, DownloadIcon, PlayIcon } from 'components';
import { type ComponentType, getContext } from 'svelte';
import type { Readable } from 'svelte/store';
import WeirStudioFileExplorer from '$lib/components/WeirStudioFileExplorer.svelte';
import {
	studioAceTheme,
	studioPrimaryButton,
	studioSecondaryButton,
} from '$lib/components/weirStudioTheme';
import { THEME_CONTEXT, type Theme } from '$lib/docs/ThemeController';

// Whatever shows the studio says which theme is in use: the site's root layout, or the
// build of the studio that a page outside this site loads (`src/embed/weir-studio.ts`).
const theme = getContext<Readable<Theme>>(THEME_CONTEXT);

export let drawerOpen = true;
export let files: Map<string, string> = new Map();
export let activeFile: string | null = null;
export let editorReady = false;
export let AceEditorComponent: ComponentType | null = null;
export let editorOptions: Record<string, unknown>;
export let linterReady = false;
export let runningTests = false;
export let packLoaded = false;

export let onToggleDrawer: () => void;
export let onCreateFile: () => void;
export let onSelectFile: (id: string) => void;
export let onRenameFile: (from: string, to: string) => void;
export let onDeleteFile: (file: string) => void;
export let onUpdateContent: (value: string) => void;
export let onRunTests: () => void;
export let onDownload: () => void;
export let onClosePack: () => void;

export let getEditorMode: (name: string) => string;
</script>

<WeirStudioFileExplorer
	{drawerOpen}
	{files}
	{activeFile}
	{onToggleDrawer}
	{onCreateFile}
	{onSelectFile}
	{onDeleteFile}
  {onRenameFile}
/>

<main class="relative z-10 flex flex-1 flex-col">
	<div class="flex items-center justify-between border-b border-black/10 bg-white/70 px-4 py-3 dark:border-white/10 dark:bg-[#1c1a16]/70">
		<div class="flex items-center gap-3">
			<div class="text-xs font-semibold uppercase tracking-[0.2em] text-black/50 dark:text-white/50">Studio</div>
			<div class="text-sm font-medium text-black/80 dark:text-white/80">{activeFile ?? 'No file selected'}</div>
		</div>
		<div class="flex items-center gap-3">
			<div class="text-xs uppercase tracking-[0.18em] text-black/40 dark:text-white/40">
				{linterReady ? 'Weir runner online' : 'Warming up harper.js'}
			</div>
			<Button
				size="xs"
				color="white"
				className={`h-8 w-8 !p-0 ${studioSecondaryButton}`}
				title="Close Weirpack"
				aria-label="Close Weirpack"
				on:click={onClosePack}
			>
				<CloseIcon className="h-3.5 w-3.5" />
			</Button>
		</div>
	</div>

	<div class="flex-1 overflow-hidden p-4">
		<Card className="h-full border-black/10 bg-white/95 p-0 shadow-[0_20px_60px_-40px_rgba(0,0,0,0.4)] dark:border-white/10 dark:bg-[#1c1a16]/95">
			{#if editorReady && AceEditorComponent}
				{#key `${activeFile}:${$theme}`}
					<svelte:component
						this={AceEditorComponent}
						width="100%"
						height="100%"
						value={activeFile ? files.get(activeFile) : ""}
						lang={getEditorMode(activeFile ?? '')}
						theme={studioAceTheme[$theme]}
						options={editorOptions}
						on:input={(event: CustomEvent<string>) => onUpdateContent(event.detail)}
					/>
				{/key}
			{:else}
				<div class="flex h-full items-center justify-center text-sm uppercase tracking-[0.3em] text-black/40 dark:text-white/40">
					Loading editor…
				</div>
			{/if}
		</Card>
	</div>
</main>

<div class="fixed bottom-6 right-6 z-20 flex items-center gap-3">
	<Button
		size="md"
		color="dark"
		pill
		className={`${studioPrimaryButton} ${runningTests ? 'opacity-70' : ''}`}
		on:click={onRunTests}
		disabled={!packLoaded || runningTests}
	>
		<PlayIcon className="h-4 w-4" />
		{runningTests ? 'Running' : 'Run tests'}
	</Button>
	<Button
		size="md"
		color="white"
		pill
		className={studioSecondaryButton}
		on:click={onDownload}
		disabled={!packLoaded}
	>
		<DownloadIcon className="h-4 w-4" />
		Download
	</Button>
</div>
