<script lang="ts">
import { Button, Card } from 'components';
import { type Dialect, WorkerLinter } from 'harper.js';
import { endpointProvider } from './generate/endpoint.ts';
import { assemblePack, type GeneratedPack, generateWeirpack } from './generate/generate.ts';
import type { PartOfSpeech, PreferenceKind, Rejection, Term } from './generate/types.ts';
import { studioPrimaryButton, studioSecondaryButton } from './weirStudioTheme';

/** The endpoint that answers the generator's requests to a language model. */
export let inferenceUrl: string;
export let onOpenPack: (files: Map<string, string>) => void;
export let onCancel: () => void;

/** Too little text gives the model nothing to find a habit in. */
const MIN_SOURCE_LENGTH = 500;
/** About 20,000 words. Each 12,000 characters is one request to the model. */
const MAX_SOURCE_LENGTH = 120_000;
/** How much of a sentence to show on each side of the word it is an example of. */
const EXAMPLE_RADIUS = 48;

const DEFAULT_PACK_NAME = 'My writing';

/** The author's journey, in order. Reading the text is part of the first step. */
const steps = ['Your writing', 'Your words', 'Your conventions'] as const;

const partOfSpeechLabels: Record<PartOfSpeech, string> = {
	properNoun: 'name',
	noun: 'noun',
	verb: 'verb',
	adjective: 'adjective',
	adverb: 'adverb',
	other: 'word',
};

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
let packName = DEFAULT_PACK_NAME;
let language: 'plaintext' | 'markdown' = 'plaintext';
let fileInputEl: HTMLInputElement | null = null;

let progress: string[] = [];
let error: string | null = null;
let abort: AbortController | null = null;

let result: GeneratedPack | null = null;
/** A sentence from the source for each word Harper did not know. */
let examples: Map<string, string> = new Map();
let keptTerms: Set<string> = new Set();
let keptTypos: Set<string> = new Set();
let keptRules: Set<string> = new Set();

$: trimmed = source.trim();
$: wordCount = trimmed ? trimmed.split(/\s+/).length : 0;
$: tooShort = trimmed.length < MIN_SOURCE_LENGTH;
$: tooLong = trimmed.length > MAX_SOURCE_LENGTH;
$: currentStep = stepOfStage[stage];
$: keptWords = keptTerms.size + keptTypos.size;

function toggle(set: Set<string>, key: string): Set<string> {
	const next = new Set(set);
	if (!next.delete(key)) {
		next.add(key);
	}
	return next;
}

/** May the author jump to this step from the step bar? */
function canVisit(step: number, stage: Stage, result: GeneratedPack | null): boolean {
	if (stage === 'working' || step === stepOfStage[stage]) {
		return false;
	}

	// The later steps have nothing to show until the text has been read.
	return step === 0 || result !== null;
}

/**
 * The part of a sentence around the word it is an example of, so that the word is in view
 * however long the sentence is.
 */
function exampleAround(
	word: string,
	examples: Map<string, string>,
): { before: string; word: string; after: string } | null {
	const example = examples.get(word);
	const at = example?.indexOf(word) ?? -1;
	if (!example || at < 0) {
		return null;
	}

	let start = Math.max(0, at - EXAMPLE_RADIUS);
	let end = Math.min(example.length, at + word.length + EXAMPLE_RADIUS);

	// Cut between words, never inside one.
	if (start > 0) {
		start = example.indexOf(' ', start) + 1;
	}
	if (end < example.length) {
		end = example.lastIndexOf(' ', end);
	}

	return {
		before: (start > 0 ? '…' : '') + example.slice(start, at),
		word,
		after: example.slice(at + word.length, end) + (end < example.length ? '…' : ''),
	};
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
		const { binary } = await import('harper.js/binary');

		const generated = await generateWeirpack({
			source: trimmed,
			provider: endpointProvider(inferenceUrl, signal),
			// A worker each, so that the page stays responsive while Harper reads the text.
			createLinter: (dialect?: Dialect) => new WorkerLinter({ binary, dialect }),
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
		examples = new Map(generated.unknownWords.map(({ word, example }) => [word, example]));
		keptTerms = new Set(generated.report.findings.terms.map(({ word }) => word));
		keptTypos = new Set();
		keptRules = new Set(generated.rules.map(({ name }) => name));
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

function openInStudio() {
	if (!result) {
		return;
	}

	const terms: Term[] = [
		...result.report.findings.terms.filter(({ word }) => keptTerms.has(word)),
		...[...keptTypos].map((word): Term => ({ word, partOfSpeech: 'other' })),
	];
	const rules = result.rules.filter(({ name }) => keptRules.has(name));

	onOpenPack(assemblePack(manifest(), terms, rules));
}

const sectionTitle = 'text-sm font-semibold text-black dark:text-white';
const sectionHelp = 'text-xs text-black/60 dark:text-white/60';
const sectionLink =
	'flex-none text-xs text-black/60 underline underline-offset-4 hover:text-black dark:text-white/60 dark:hover:text-white';
const checkbox =
	'size-4 flex-none cursor-pointer rounded border-black/30 text-primary-700 focus:ring-primary-300 dark:border-white/30 dark:bg-black/40 dark:text-primary dark:focus:ring-primary-700';
const tag =
	'flex-none rounded-full border border-black/10 px-2 py-0.5 text-[10px] uppercase tracking-[0.15em] text-black/50 dark:border-white/15 dark:text-white/50';
const field =
	'w-full rounded-lg border border-black/15 bg-white px-3 py-2 text-sm text-black placeholder-black/40 focus:border-primary-700 focus:ring-0 dark:border-white/15 dark:bg-black/40 dark:text-white dark:placeholder-white/40 dark:focus:border-primary';
const body = 'flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-8 pt-2 pb-6';
const footer =
	'flex items-center justify-between gap-3 border-t border-black/10 px-8 py-4 dark:border-white/10';
const footerNote = 'text-xs text-black/50 dark:text-white/50';
const emptyNote = 'text-sm text-black/70 dark:text-white/70';

/** A word is a card, like an entry in a dictionary. */
const wordCard = 'flex cursor-pointer items-start gap-3 rounded-lg border p-3 transition-colors';
const wordCardKept =
	'border-primary-300 bg-primary-50/70 dark:border-primary-700 dark:bg-primary-950/60';
const wordCardLeft = 'border-black/10 opacity-60 hover:opacity-100 dark:border-white/10';
const headword = 'font-serif text-lg leading-tight font-semibold text-black dark:text-white';
const highlight = 'rounded bg-primary-200/70 px-0.5 text-black dark:bg-primary-800 dark:text-white';

/**
 * A convention is a correction: the other forms, then the author's form. The other forms
 * are not struck through, because the line would hide a hyphen, which is often the point.
 */
const conventionRow =
	'flex cursor-pointer items-center gap-3 rounded-lg border border-black/10 px-3 py-2.5 transition-opacity dark:border-white/10';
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

			<ol class="flex list-none items-center gap-3 pl-0" aria-label="Steps">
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
						Paste a chapter or two of your own work. Harper picks out your names, invented words and
						spelling habits, and turns them into a Weirpack that checks the rest of your writing against them.
					</p>
				{:else if stage === 'working'}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Reading your writing</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">This usually takes a minute or two.</p>
				{:else if stage === 'words'}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Teach Harper your words</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">
						Harper didn't know these words. The ones you keep go in your pack's dictionary, so Harper
						stops flagging them and suggests them when you mistype one.
					</p>
				{:else}
					<h2 class="text-2xl font-semibold text-black dark:text-white">Keep your writing consistent</h2>
					<p class="mt-0! text-sm text-black/60 dark:text-white/60">
						These are habits Harper noticed in your writing. Each one you keep becomes a rule that
						corrects the other forms to yours.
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
						class={`${field} h-56 resize-y leading-relaxed`}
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
				<ol class="list-none space-y-2 pl-0 text-sm" aria-live="polite">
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
			{@const { findings, lintsBefore, lintsAfter, dialect } = result.report}

			<div class={body}>
				<div class="rounded-lg border border-black/10 bg-[#fef4e7]/60 px-4 py-3 text-sm text-black/80 dark:border-white/10 dark:bg-white/5 dark:text-white/80">
					Harper read this as {dialect} English and flagged {lintsBefore.total.toLocaleString()}
					{lintsBefore.total === 1 ? 'thing' : 'things'} in it. With everything it found for your
					pack, it flags {lintsAfter.total.toLocaleString()}.
				</div>

				{#if findings.terms.length + findings.typos.length === 0}
					<p class={emptyNote}>Harper knew every word in this text, so there is nothing to add to a dictionary.</p>
				{/if}

				{#if findings.terms.length}
					<section class="space-y-3">
						<div class="flex items-end justify-between gap-3">
							<div>
								<div class={sectionTitle}>Names and terms ({findings.terms.length})</div>
								<div class={sectionHelp}>Words that look deliberate. Deselect any that aren't yours.</div>
							</div>
							<button
								class={sectionLink}
								type="button"
								on:click={() =>
									(keptTerms = keptTerms.size ? new Set() : new Set(findings.terms.map(({ word }) => word)))}
							>
								{keptTerms.size ? 'Deselect all' : 'Select all'}
							</button>
						</div>
						<div class="grid gap-2 sm:grid-cols-2">
							{#each findings.terms as term (term.word)}
								{@const kept = keptTerms.has(term.word)}
								{@const example = exampleAround(term.word, examples)}
								<label class={`${wordCard} ${kept ? wordCardKept : wordCardLeft}`}>
									<input class={`mt-1 ${checkbox}`} type="checkbox" checked={kept} on:change={() => (keptTerms = toggle(keptTerms, term.word))} />
									<span class="min-w-0 flex-1">
										<span class="flex items-baseline gap-2">
											<span class={headword}>{term.word}</span>
											<span class="text-xs italic text-black/50 dark:text-white/50">{partOfSpeechLabels[term.partOfSpeech]}</span>
										</span>
										{#if example}
											<span class="mt-1 block text-xs leading-snug text-black/60 dark:text-white/60">
												{example.before}<mark class={highlight}>{example.word}</mark>{example.after}
											</span>
										{/if}
									</span>
								</label>
							{/each}
						</div>
					</section>
				{/if}

				{#if findings.typos.length}
					<section class="space-y-3">
						<div>
							<div class={sectionTitle}>Possible typos ({findings.typos.length})</div>
							<div class={sectionHelp}>These look like slips, so they are left out. Select any you meant.</div>
						</div>
						<div class="grid gap-2 sm:grid-cols-2">
							{#each findings.typos as word (word)}
								{@const kept = keptTypos.has(word)}
								{@const example = exampleAround(word, examples)}
								<label class={`${wordCard} border-dashed ${kept ? wordCardKept : wordCardLeft}`}>
									<input class={`mt-1 ${checkbox}`} type="checkbox" checked={kept} on:change={() => (keptTypos = toggle(keptTypos, word))} />
									<span class="min-w-0 flex-1">
										<span class={headword}>{word}</span>
										{#if example}
											<span class="mt-1 block text-xs leading-snug text-black/60 dark:text-white/60">
												{example.before}<mark class={highlight}>{example.word}</mark>{example.after}
											</span>
										{/if}
									</span>
								</label>
							{/each}
						</div>
					</section>
				{/if}
			</div>

			<div class={footer}>
				<span class={footerNote}>
					{keptWords} {keptWords === 1 ? 'word' : 'words'} for the dictionary
				</span>
				<div class="flex items-center gap-3">
					<Button color="white" size="md" className={studioSecondaryButton} on:click={() => (stage = 'source')}>Back</Button>
					<Button color="dark" size="md" className={studioPrimaryButton} on:click={() => (stage = 'conventions')}>
						Next: your conventions
					</Button>
				</div>
			</div>
		{:else if result}
			{@const { rules } = result}
			{@const { rejected } = result.report}

			<div class={body}>
				{#if rules.length === 0}
					<p class={emptyNote}>
						Harper found no habits it could turn into rules. A longer sample may give it more to work with.
					</p>
				{:else}
					<section class="space-y-3">
						<div class="flex items-end justify-between gap-3">
							<div class={sectionHelp}>
								Every rule here passed its own tests and leaves the text you pasted as it is.
							</div>
							<button
								class={sectionLink}
								type="button"
								on:click={() => (keptRules = keptRules.size ? new Set() : new Set(rules.map(({ name }) => name)))}
							>
								{keptRules.size ? 'Deselect all' : 'Select all'}
							</button>
						</div>
						<div class="space-y-2">
							{#each rules as rule (rule.name)}
								{@const kept = keptRules.has(rule.name)}
								<label class={`${conventionRow} ${kept ? '' : 'opacity-50 hover:opacity-100'}`}>
									<input class={checkbox} type="checkbox" checked={kept} on:change={() => (keptRules = toggle(keptRules, rule.name))} />
									<span class="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 font-mono text-sm">
										{#each rule.preference.insteadOf as form}
											<span class={wrongForm}>{form}</span>
										{/each}
										<span class="text-black/40 dark:text-white/40" aria-hidden="true">→</span>
										<span class="sr-only">becomes</span>
										<span class={rightForm}>{rule.preference.prefer}</span>
									</span>
									<span class={tag}>{kindLabels[rule.preference.kind]}</span>
								</label>
							{/each}
						</div>
					</section>
				{/if}

				{#if rejected.length}
					<details class="text-sm">
						<summary class="cursor-pointer text-black/60 dark:text-white/60">
							Left out ({rejected.length})
						</summary>
						<ul class="mt-2 list-none space-y-2 pl-0">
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
					Your pack: {keptWords} {keptWords === 1 ? 'word' : 'words'} and {keptRules.size}
					{keptRules.size === 1 ? 'rule' : 'rules'}
				</span>
				<div class="flex items-center gap-3">
					<Button color="white" size="md" className={studioSecondaryButton} on:click={() => (stage = 'words')}>Back</Button>
					<Button color="dark" size="md" className={studioPrimaryButton} disabled={keptWords + keptRules.size === 0} on:click={openInStudio}>
						Open in Studio
					</Button>
				</div>
			</div>
		{/if}
	</Card>
</div>
