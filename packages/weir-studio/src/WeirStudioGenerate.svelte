<script lang="ts">
import { Button, Card, CloseIcon, PlusIcon } from 'components';
import { type BinaryModule, type Dialect, WorkerLinter } from 'harper.js';
import { endpointProvider } from './generate/endpoint.ts';
import { gateRules } from './generate/gate.ts';
import { assemblePack, type GeneratedPack, generateWeirpack } from './generate/generate.ts';
import { buildRule } from './generate/rules.ts';
import type {
	GeneratedRule,
	LinterFactory,
	PreferenceKind,
	Rejection,
	Term,
} from './generate/types.ts';
import { studioPrimaryButton, studioSecondaryButton } from './weirStudioTheme';

/** The endpoint that answers the generator's requests to a language model. */
export let inferenceUrl: string;
export let onOpenPack: (files: Map<string, string>) => void;
export let onCancel: () => void;

/** Too little text gives the model nothing to find a habit in. */
const MIN_SOURCE_LENGTH = 500;
/** About 20,000 words. Each 12,000 characters is one request to the model. */
const MAX_SOURCE_LENGTH = 120_000;
/** The note goes with every request, so it is kept short. */
const MAX_NOTES_LENGTH = 1_000;

const DEFAULT_PACK_NAME = 'My writing';

/** One word as a dictionary can hold it: no spaces, and nothing a dictionary file reads as syntax. */
const DICTIONARY_WORD = /^[\p{L}\p{N}]+(?:['’.-][\p{L}\p{N}]+)*$/u;

/** The author's journey, in order. Reading the text is part of the first step. */
const steps = ['Your writing', 'Your words', 'Your conventions'] as const;

const kindLabels: Record<PreferenceKind, string> = {
	spelling: 'spelling',
	hyphenation: 'hyphenation',
	capitalization: 'capitalization',
	wordChoice: 'word choice',
	punctuation: 'punctuation',
};

const rejectionLabels: Record<Rejection['reason'], string> = {
	invalid: 'Could not be written as a rule',
	compile: 'The rule did not compile',
	tests: 'The rule failed its own tests',
	firesOnSource: 'The rule would change your own text',
};

type Stage = 'source' | 'working' | 'words' | 'conventions';

const stepOfStage: Record<Stage, number> = { source: 0, working: 0, words: 1, conventions: 2 };
const stageOfStep: Stage[] = ['source', 'words', 'conventions'];

let stage: Stage = 'source';

let source = '';
let notes = '';
let packName = DEFAULT_PACK_NAME;
let language: 'plaintext' | 'markdown' = 'plaintext';
let fileInputEl: HTMLInputElement | null = null;

let progress: string[] = [];
let error: string | null = null;
let abort: AbortController | null = null;

let result: GeneratedPack | null = null;
/** The text the result was generated from, which a rule added later is built against. */
let generatedFrom = '';
let createLinter: LinterFactory | null = null;

/** The words going into the pack's dictionary. */
let words: Term[] = [];
/** Words that could go in: the ones taken for typos, and the ones the author removed. */
let spareWords: Term[] = [];
let newWord = '';
let wordError: string | null = null;

/** The conventions going into the pack as rules. */
let rules: GeneratedRule[] = [];
let removedRules: GeneratedRule[] = [];
let newInsteadOf = '';
let newPrefer = '';
let conventionError: string | null = null;
let addingConvention = false;

$: trimmed = source.trim();
$: wordCount = trimmed ? trimmed.split(/\s+/).length : 0;
$: tooShort = trimmed.length < MIN_SOURCE_LENGTH;
$: tooLong = trimmed.length > MAX_SOURCE_LENGTH;
$: currentStep = stepOfStage[stage];

/** May the author jump to this step from the step bar? */
function canVisit(step: number, stage: Stage, result: GeneratedPack | null): boolean {
	if (stage === 'working' || step === stepOfStage[stage]) {
		return false;
	}

	// The later steps have nothing to show until the text has been read.
	return step === 0 || result !== null;
}

async function readFile(event: Event) {
	const input = event.currentTarget as HTMLInputElement;
	const file = input.files?.[0];
	if (!file) {
		return;
	}

	source = await file.text();
	language = /\.(md|markdown)$/i.test(file.name) ? 'markdown' : 'plaintext';
	// The file's name is a better guess than ours, but not than the author's.
	if (packName.trim() === '' || packName === DEFAULT_PACK_NAME) {
		packName = file.name.replace(/\.[^.]+$/, '') || DEFAULT_PACK_NAME;
	}
	input.value = '';
}

function manifest(): Record<string, unknown> {
	const name = packName.trim() || DEFAULT_PACK_NAME;

	return {
		name,
		author: 'Anonymous',
		version: '0.1.0',
		description: `Names, terms and conventions found in ${name}.`,
		license: 'All rights reserved',
	};
}

async function generate() {
	stage = 'working';
	progress = [];
	error = null;
	abort = new AbortController();
	const { signal } = abort;

	try {
		const { binary }: { binary: BinaryModule } = await import('harper.js/binary');
		// A worker each, so that the page stays responsive while Harper reads the text.
		const linters: LinterFactory = (dialect?: Dialect) => new WorkerLinter({ binary, dialect });

		const generated = await generateWeirpack({
			source: trimmed,
			notes,
			provider: endpointProvider(inferenceUrl, signal),
			createLinter: linters,
			manifest: manifest(),
			lintOptions: { language },
			onProgress: (message) => {
				progress = [...progress, message];
			},
		});

		if (signal.aborted) {
			return;
		}

		result = generated;
		generatedFrom = trimmed;
		createLinter = linters;
		words = generated.report.findings.terms;
		spareWords = generated.report.findings.typos.map((word) => ({ word, partOfSpeech: 'other' }));
		rules = generated.rules;
		removedRules = [];
		wordError = null;
		conventionError = null;
		stage = 'words';
	} catch (cause) {
		if (signal.aborted) {
			return;
		}

		error = cause instanceof Error ? cause.message : String(cause);
		stage = 'source';
	}
}

function cancelGenerating() {
	abort?.abort();
	stage = 'source';
}

function removeWord(term: Term) {
	words = words.filter(({ word }) => word !== term.word);
	spareWords = [...spareWords, term];
}

function restoreWord(term: Term) {
	spareWords = spareWords.filter(({ word }) => word !== term.word);
	words = [term, ...words];
}

function addWord() {
	const word = newWord.trim();
	wordError = null;

	if (!word) {
		return;
	}
	if (!DICTIONARY_WORD.test(word)) {
		wordError = 'Add one word at a time, made of letters, digits, hyphens or apostrophes.';
		return;
	}
	if (words.some((term) => term.word === word)) {
		wordError = `${word} is already in the list.`;
		return;
	}

	// One the author set aside comes back as it was. A new one that starts with a capital
	// is taken for a name, which lets Harper correct its capitalization.
	const spare = spareWords.find((term) => term.word === word);
	spareWords = spareWords.filter((term) => term !== spare);
	words = [
		spare ?? { word, partOfSpeech: word[0] === word[0].toLowerCase() ? 'other' : 'properNoun' },
		...words,
	];
	newWord = '';
}

function removeRule(rule: GeneratedRule) {
	rules = rules.filter(({ name }) => name !== rule.name);
	removedRules = [...removedRules, rule];
}

function restoreRule(rule: GeneratedRule) {
	removedRules = removedRules.filter(({ name }) => name !== rule.name);
	rules = [rule, ...rules];
}

/** The forms without the spaces, hyphens and capitals that hyphenation plays with. */
function bare(form: string): string {
	return form.toLowerCase().replace(/[\s-]/g, '');
}

async function addConvention() {
	const prefer = newPrefer.trim();
	const insteadOf = newInsteadOf
		.split(',')
		.map((form) => form.trim())
		.filter(Boolean);
	conventionError = null;

	if (!result || !createLinter) {
		return;
	}
	if (!prefer || !insteadOf.length) {
		conventionError = 'Give the form you write, and at least one form to correct.';
		return;
	}
	if (insteadOf.every((form) => form.toLowerCase() === prefer.toLowerCase())) {
		conventionError =
			'A rule cannot correct capitalization alone yet. The forms must differ in more than their capitals.';
		return;
	}

	addingConvention = true;

	try {
		const taken = new Set([...rules, ...removedRules].map(({ name }) => name));
		const kind: PreferenceKind = insteadOf.every((form) => bare(form) === bare(prefer))
			? 'hyphenation'
			: 'wordChoice';
		const built = buildRule({ prefer, insteadOf, kind, stated: true }, generatedFrom, taken);

		// The author's own rule is tested like any other before it joins the pack.
		const rejection =
			'source' in built
				? (await gateRules([built], generatedFrom, createLinter, { language })).rejected[0]
				: built;

		if (rejection || !('source' in built)) {
			conventionError = `${rejectionLabels[rejection.reason]}. ${rejection.detail}`;
			return;
		}

		rules = [built, ...rules];
		newPrefer = '';
		newInsteadOf = '';
	} catch (cause) {
		conventionError = cause instanceof Error ? cause.message : String(cause);
	} finally {
		addingConvention = false;
	}
}

function openInStudio() {
	onOpenPack(assemblePack(manifest(), words, rules));
}

const sectionTitle = 'text-sm font-semibold text-black dark:text-white';
const sectionHelp = 'text-xs text-black/60 dark:text-white/60';
const tag =
	'flex-none rounded-full border border-black/10 px-2 py-0.5 text-[10px] uppercase tracking-[0.15em] text-black/50 dark:border-white/15 dark:text-white/50';
const field =
	'w-full rounded-lg border border-black/15 bg-white px-3 py-2 text-sm text-black placeholder-black/40 focus:border-primary-700 focus:ring-0 dark:border-white/15 dark:bg-black/40 dark:text-white dark:placeholder-white/40 dark:focus:border-primary';
const fieldError = 'text-xs text-red-700 dark:text-red-300';
const body = 'flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-8 pt-2 pb-6';
const footer =
	'flex items-center justify-between gap-3 border-t border-black/10 px-8 py-4 dark:border-white/10';
const footerNote = 'text-xs text-black/50 dark:text-white/50';
const emptyNote = 'text-sm text-black/70 dark:text-white/70';
const addForm =
	'flex flex-wrap items-end gap-2 rounded-lg border border-dashed border-black/20 p-3 dark:border-white/20';
const iconButton =
	'grid size-6 flex-none place-items-center rounded-full text-black/50 hover:bg-black/10 hover:text-black dark:text-white/50 dark:hover:bg-white/15 dark:hover:text-white';

/** A word is a chip: it is in the list or it is not. */
const wordChip =
	'flex items-center gap-1 rounded-full border border-primary-300 bg-primary-50/70 py-1 pr-1 pl-3 text-sm font-medium text-black dark:border-primary-700 dark:bg-primary-950/60 dark:text-white';
const spareChip =
	'flex items-center gap-1 rounded-full border border-dashed border-black/25 py-1 pr-1 pl-3 text-sm text-black/60 dark:border-white/25 dark:text-white/60';

/**
 * A convention is a correction: the other forms, then the author's form. The other forms
 * are not struck through, because the line would hide a hyphen, which is often the point.
 */
const conventionRow =
	'flex items-center gap-3 rounded-lg border border-black/10 px-3 py-2 dark:border-white/10';
const wrongForm =
	'rounded bg-red-50 px-1.5 py-0.5 text-red-900 dark:bg-red-950/70 dark:text-red-200';
const rightForm =
	'rounded bg-green-50 px-1.5 py-0.5 font-semibold text-green-900 dark:bg-green-950/70 dark:text-green-200';
</script>

<div class="absolute inset-0 z-30 flex items-center justify-center bg-[#fef4e7]/95 dark:bg-black/90">
	<Card className="flex max-h-[92vh] w-[min(780px,94vw)] flex-col overflow-hidden border-black/10 bg-white/95 p-0! dark:border-white/10 dark:bg-[#1c1a16]/95">
		<div class="space-y-5 px-8 pt-8 pb-4">
			<div class="text-xs font-semibold uppercase tracking-[0.25em] text-black/50 dark:text-white/50">
				Weir Studio · Generate a Weirpack
			</div>

			<ol class="flex list-none items-center gap-3 pl-0!" aria-label="Steps">
				{#each steps as label, step}
					{@const done = step < currentStep}
					{@const current = step === currentStep}
					<li class={`flex items-center gap-3 ${step < steps.length - 1 ? 'flex-1' : ''}`}>
						<button
							class="flex items-center gap-2 disabled:cursor-default"
							type="button"
							disabled={!canVisit(step, stage, result)}
							aria-current={current ? 'step' : undefined}
							on:click={() => (stage = stageOfStep[step])}
						>
							<span
								class={`grid size-7 flex-none place-items-center rounded-full border text-xs font-semibold ${
									current
										? 'border-black bg-black text-white dark:border-white dark:bg-white dark:text-black'
										: done
											? 'border-primary-700 bg-primary-700 text-white dark:border-primary dark:bg-primary dark:text-black'
											: 'border-black/20 text-black/40 dark:border-white/20 dark:text-white/40'
								}`}
							>
								{#if done}
									<span aria-hidden="true">✓</span><span class="sr-only">Done:</span>
								{:else}
									{step + 1}
								{/if}
							</span>
							<span
								class={`text-sm whitespace-nowrap ${
									current
										? 'font-semibold text-black dark:text-white'
										: 'text-black/50 dark:text-white/50'
								}`}
							>
								{label}
							</span>
						</button>
						{#if step < steps.length - 1}
							<span
								class={`h-px flex-1 ${done ? 'bg-primary-700 dark:bg-primary' : 'bg-black/15 dark:bg-white/15'}`}
								aria-hidden="true"
							></span>
						{/if}
					</li>
				{/each}
			</ol>

			<div class="space-y-2">
				{#if stage === 'source'}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Start with your writing</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">
						Provide a sample of your writing. This could be a chapter, an essay, or an article. Unique
						terms and styles will be identified and turned into a set of rules.
					</p>
				{:else if stage === 'working'}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Reading your writing</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">This usually takes a minute or two.</p>
				{:else if stage === 'words'}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Teach Harper your words</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">
						These go in your pack's dictionary, so Harper stops flagging them and suggests them when
						you mistype one. Remove any that aren't yours, and add any that are missing.
					</p>
				{:else}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Keep your writing consistent</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">
						Each of these becomes a rule that corrects the other forms to yours. Remove any you don't
						want, and add your own.
					</p>
				{/if}
			</div>
		</div>

		{#if stage === 'source'}
			<div class={body}>
				{#if error}
					<div class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900 dark:border-red-800 dark:bg-red-950 dark:text-red-100" role="alert">
						{error}
					</div>
				{/if}

				<div class="space-y-2">
					<textarea
						class={`${field} h-44 resize-y leading-relaxed`}
						placeholder="Paste your writing here."
						aria-label="Your writing"
						bind:value={source}
					></textarea>
					<div class="flex items-center justify-between gap-3 text-xs text-black/50 dark:text-white/50">
						<span>
							{#if tooLong}
								<span class="text-red-700 dark:text-red-300">
									That is more than Harper can read at once. Trim it to about 20,000 words.
								</span>
							{:else if wordCount === 0}
								A chapter or more works best.
							{:else if tooShort}
								{wordCount.toLocaleString()} words. Add more: a chapter or more works best.
							{:else}
								{wordCount.toLocaleString()} words
							{/if}
						</span>
						<input class="hidden" type="file" accept=".txt,.md,.markdown,text/plain,text/markdown" bind:this={fileInputEl} on:change={readFile} />
						<button class="underline underline-offset-4 hover:text-black dark:hover:text-white" type="button" on:click={() => fileInputEl?.click()}>
							Or choose a text file
						</button>
					</div>
				</div>

				<label class="block space-y-1">
					<span class={`block ${sectionTitle}`}>
						Is there anything you want to call out in your writing that may not be obvious by looking
						at the text provided?
						<span class="font-normal text-black/50 dark:text-white/50">Optional</span>
					</span>
					<textarea
						class={`${field} h-20 resize-y leading-relaxed`}
						placeholder="For example: Urithiru is a city. I always write OK, never okay."
						maxlength={MAX_NOTES_LENGTH}
						bind:value={notes}
					></textarea>
				</label>

				<label class="block space-y-1">
					<span class={`block ${sectionTitle}`}>Name of the pack</span>
					<input class={field} type="text" bind:value={packName} />
				</label>

				<p class="mt-0! text-xs text-black/60 dark:text-white/60">
					Your text is sent to a language model in the cloud to be read. It is not stored, and it is
					not used to train any model. The Weirpack is built here in your browser.
				</p>
			</div>

			<div class={`${footer} justify-end!`}>
				<Button color="white" size="md" className={studioSecondaryButton} on:click={onCancel}>Back</Button>
				<Button color="dark" size="md" className={studioPrimaryButton} disabled={tooShort || tooLong} on:click={generate}>
					Generate
				</Button>
			</div>
		{:else if stage === 'working'}
			<div class={body}>
				<ol class="list-none space-y-2 pl-0! text-sm" aria-live="polite">
					{#each progress as message, index}
						<li class={`flex items-center gap-3 ${index === progress.length - 1 ? 'text-black dark:text-white' : 'text-black/40 dark:text-white/40'}`}>
							{#if index === progress.length - 1}
								<svg class="size-4 flex-none animate-spin motion-reduce:animate-none" viewBox="0 0 20 20" fill="none" aria-hidden="true">
									<circle cx="10" cy="10" r="8" stroke="currentColor" stroke-width="2" opacity="0.25" />
									<path d="M10 2a8 8 0 0 1 8 8" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
								</svg>
							{:else}
								<span class="size-4 flex-none text-center leading-4" aria-hidden="true">✓</span>
							{/if}
							{message}
						</li>
					{:else}
						<li class="text-black/60 dark:text-white/60">Starting Harper.</li>
					{/each}
				</ol>
			</div>

			<div class={`${footer} justify-end!`}>
				<Button color="white" size="md" className={studioSecondaryButton} on:click={cancelGenerating}>Cancel</Button>
			</div>
		{:else if stage === 'words' && result}
			{@const { lintsBefore, lintsAfter, dialect } = result.report}

			<div class={body}>
				<div class="rounded-lg border border-black/10 bg-[#fef4e7]/60 px-4 py-3 text-sm text-black/80 dark:border-white/10 dark:bg-white/5 dark:text-white/80">
					Harper read this as {dialect} English and flagged {lintsBefore.total.toLocaleString()}
					{lintsBefore.total === 1 ? 'thing' : 'things'} in it. With everything it found for your
					pack, it flags {lintsAfter.total.toLocaleString()}.
				</div>

				<section class="space-y-3">
					<div class={sectionTitle}>In your dictionary ({words.length})</div>
					<form class={addForm} on:submit|preventDefault={addWord}>
						<label class="min-w-48 flex-1 space-y-1">
							<span class={`block ${sectionHelp}`}>Add a word</span>
							<input class={field} type="text" placeholder="A name or a term" bind:value={newWord} on:input={() => (wordError = null)} />
						</label>
						<Button color="white" size="md" type="submit" className={studioSecondaryButton} disabled={!newWord.trim()}>
							<PlusIcon className="size-4" />
							Add
						</Button>
						{#if wordError}
							<div class={`w-full ${fieldError}`} role="alert">{wordError}</div>
						{/if}
					</form>

					{#if words.length}
						<ul class="flex list-none flex-wrap gap-2 pl-0!">
							{#each words as term (term.word)}
								<li class={wordChip}>
									{term.word}
									<button class={iconButton} type="button" aria-label={`Remove ${term.word}`} title="Remove" on:click={() => removeWord(term)}>
										<CloseIcon className="size-3" />
									</button>
								</li>
							{/each}
						</ul>
					{:else}
						<p class={emptyNote}>No words yet. Add the names and terms Harper should know.</p>
					{/if}

				</section>

				{#if spareWords.length}
					<section class="space-y-3">
						<div>
							<div class={sectionTitle}>Left out ({spareWords.length})</div>
							<div class={sectionHelp}>Words that look like typos, and words you removed. Add back any you want.</div>
						</div>
						<ul class="flex list-none flex-wrap gap-2 pl-0!">
							{#each spareWords as term (term.word)}
								<li class={spareChip}>
									{term.word}
									<button class={iconButton} type="button" aria-label={`Add ${term.word}`} title="Add" on:click={() => restoreWord(term)}>
										<PlusIcon className="size-3" />
									</button>
								</li>
							{/each}
						</ul>
					</section>
				{/if}
			</div>

			<div class={footer}>
				<span class={footerNote}>
					{words.length} {words.length === 1 ? 'word' : 'words'} for the dictionary
				</span>
				<div class="flex items-center gap-3">
					<Button color="white" size="md" className={studioSecondaryButton} on:click={() => (stage = 'source')}>Back</Button>
					<Button color="dark" size="md" className={studioPrimaryButton} on:click={() => (stage = 'conventions')}>
						Next: your conventions
					</Button>
				</div>
			</div>
		{:else if result}
			{@const { rejected } = result.report}

			<div class={body}>
				<section class="space-y-3">
					<div class={sectionTitle}>In your pack ({rules.length})</div>
					<form class={addForm} on:submit|preventDefault={addConvention}>
						<label class="min-w-40 flex-1 space-y-1">
							<span class={`block ${sectionHelp}`}>Instead of</span>
							<input class={`${field} font-mono`} type="text" placeholder="okay, ok" bind:value={newInsteadOf} on:input={() => (conventionError = null)} />
						</label>
						<label class="min-w-40 flex-1 space-y-1">
							<span class={`block ${sectionHelp}`}>Write</span>
							<input class={`${field} font-mono`} type="text" placeholder="OK" bind:value={newPrefer} on:input={() => (conventionError = null)} />
						</label>
						<Button
							color="white"
							size="md"
							type="submit"
							className={studioSecondaryButton}
							state={addingConvention ? 'loading' : 'idle'}
							disabled={!newPrefer.trim() || !newInsteadOf.trim()}
						>
							{#if !addingConvention}<PlusIcon className="size-4" />{/if}
							Add
						</Button>
						<div class={`w-full ${sectionHelp}`}>
							Separate several forms with commas. A new rule is tested before it joins the list.
						</div>
						{#if conventionError}
							<div class={`w-full ${fieldError}`} role="alert">{conventionError}</div>
						{/if}
					</form>

					{#if rules.length}
						<ul class="list-none space-y-2 pl-0!">
							{#each rules as rule (rule.name)}
								<li class={conventionRow}>
									<span class="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 font-mono text-sm">
										{#each rule.preference.insteadOf as form}
											<span class={wrongForm}>{form}</span>
										{/each}
										<span class="text-black/40 dark:text-white/40" aria-hidden="true">→</span>
										<span class="sr-only">becomes</span>
										<span class={rightForm}>{rule.preference.prefer}</span>
									</span>
									<span class={tag}>{kindLabels[rule.preference.kind]}</span>
									<button
										class={iconButton}
										type="button"
										aria-label={`Remove the rule for ${rule.preference.prefer}`}
										title="Remove"
										on:click={() => removeRule(rule)}
									>
										<CloseIcon className="size-3" />
									</button>
								</li>
							{/each}
						</ul>
					{:else}
						<p class={emptyNote}>No conventions yet. Add the forms you always write a certain way.</p>
					{/if}

				</section>

				{#if removedRules.length}
					<section class="space-y-3">
						<div class={sectionTitle}>Removed ({removedRules.length})</div>
						<ul class="list-none space-y-2 pl-0!">
							{#each removedRules as rule (rule.name)}
								<li class={`${conventionRow} border-dashed opacity-70`}>
									<span class="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 font-mono text-sm">
										{#each rule.preference.insteadOf as form}
											<span class={wrongForm}>{form}</span>
										{/each}
										<span class="text-black/40 dark:text-white/40" aria-hidden="true">→</span>
										<span class="sr-only">becomes</span>
										<span class={rightForm}>{rule.preference.prefer}</span>
									</span>
									<button
										class={iconButton}
										type="button"
										aria-label={`Add back the rule for ${rule.preference.prefer}`}
										title="Add back"
										on:click={() => restoreRule(rule)}
									>
										<PlusIcon className="size-3" />
									</button>
								</li>
							{/each}
						</ul>
					</section>
				{/if}

				{#if rejected.length}
					<details class="text-sm">
						<summary class="cursor-pointer text-black/60 dark:text-white/60">
							Found but not usable ({rejected.length})
						</summary>
						<ul class="mt-2 list-none space-y-2 pl-0!">
							{#each rejected as rejection (rejection.name)}
								<li class="rounded-md px-2 text-xs text-black/60 dark:text-white/60">
									<span class="font-medium text-black/80 dark:text-white/80">{rejection.name}</span>:
									{rejectionLabels[rejection.reason]}. {rejection.detail}
								</li>
							{/each}
						</ul>
					</details>
				{/if}
			</div>

			<div class={footer}>
				<span class={footerNote}>
					Your pack: {words.length} {words.length === 1 ? 'word' : 'words'} and {rules.length}
					{rules.length === 1 ? 'rule' : 'rules'}
				</span>
				<div class="flex items-center gap-3">
					<Button color="white" size="md" className={studioSecondaryButton} on:click={() => (stage = 'words')}>Back</Button>
					<Button color="dark" size="md" className={studioPrimaryButton} disabled={words.length + rules.length === 0} on:click={openInStudio}>
						Open in Studio
					</Button>
				</div>
			</div>
		{/if}
	</Card>
</div>
