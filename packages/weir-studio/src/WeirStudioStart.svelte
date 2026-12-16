<script lang="ts">
import { Button, Card } from 'components';
import { studioPrimaryButton, studioSecondaryButton } from './weirStudioTheme';

export let onUpload: () => void;
export let onOpenExample: () => void;
export let onCreateEmpty: () => void;
/** Offered only where the studio has a language model to ask. */
export let onGenerate: (() => void) | null = null;
export let onUploadChange: (event: Event) => void;
export let fileInputEl: HTMLInputElement | null = null;
export let loading = false;
export let loadingLabel = 'Checking for saved Weirpack...';
</script>

<div class="absolute inset-0 z-30 flex items-center justify-center bg-[#fef4e7]/95 dark:bg-black/90">
	<Card className="w-[min(640px,90vw)] space-y-6 border-black/10 bg-white/95 p-8 dark:border-white/10 dark:bg-[#1c1a16]/95">
		<div class="space-y-2">
			<div class="text-xs font-semibold uppercase tracking-[0.25em] text-black/50 dark:text-white/50">Weir Studio</div>
			{#if loading}
				<h2 class="text-2xl font-semibold text-black dark:text-white">Restoring session</h2>
				<p class="text-sm text-black/60 dark:text-white/60">{loadingLabel}</p>
			{:else}
				<h2 class="text-2xl font-semibold text-black dark:text-white">Choose how to start</h2>
				<p class="text-sm text-black/60 dark:text-white/60">
					Load a Weirpack to edit rules, run tests, and export updates.
				</p>
			{/if}
		</div>

		<div class={`grid gap-3 ${loading ? 'opacity-60' : ''}`}>
			<input
				class="hidden"
				type="file"
				accept=".weirpack,application/zip"
				bind:this={fileInputEl}
				on:change={onUploadChange}
			/>
			<Button
				color="dark"
				size="md"
				className={`w-full justify-between ${studioPrimaryButton}`}
				on:click={onUpload}
				disabled={loading}
			>
				<span>Upload an existing Weirpack</span>
				<span class="text-xs uppercase tracking-[0.2em] text-white/60 dark:text-black/50">Upload</span>
			</Button>
			<Button
				color="white"
				size="md"
				className={`w-full justify-between ${studioSecondaryButton}`}
				on:click={onOpenExample}
				disabled={loading}
			>
				<span>Open example Weirpack</span>
				<span class="text-xs uppercase tracking-[0.2em] text-black/40 dark:text-white/40">Example</span>
			</Button>
			<Button
				color="white"
				size="md"
				className={`w-full justify-between ${studioSecondaryButton}`}
				on:click={onCreateEmpty}
				disabled={loading}
			>
				<span>Create an empty Weirpack</span>
				<span class="text-xs uppercase tracking-[0.2em] text-black/40 dark:text-white/40">Empty</span>
			</Button>
			{#if onGenerate}
				<div class="flex items-center gap-3 pt-2 text-xs uppercase tracking-[0.2em] text-black/40 dark:text-white/40">
					<span class="h-px flex-1 bg-black/10 dark:bg-white/10"></span>
					Or start from your own work
					<span class="h-px flex-1 bg-black/10 dark:bg-white/10"></span>
				</div>
				<Button
					color="white"
					size="md"
					className={`w-full justify-between ${studioSecondaryButton}`}
					on:click={onGenerate}
					disabled={loading}
				>
					<span>Generate a Weirpack from your writing</span>
					<span class="text-xs uppercase tracking-[0.2em] text-black/40 dark:text-white/40">Generate</span>
				</Button>
			{/if}
		</div>
	</Card>
</div>
