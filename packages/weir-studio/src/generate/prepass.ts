import type { Dialect, LintOptions } from 'harper.js';
import type { LinterFactory, UnknownWord } from './types.ts';

export type Prepass = {
	/** The dialect under which Harper finds the fewest spelling problems in the source. */
	dialect: Dialect;
	unknownWords: UnknownWord[];
	/** How many spelling problems stock Harper reports in the source under that dialect. */
	spellingLints: number;
};

/** The name of the rule that reports words missing from Harper's dictionary. */
const SPELL_CHECK = 'SpellCheck';

const MAX_EXAMPLE_LENGTH = 240;

/**
 * Whether a sentence ends at `index`: at a closing mark, or at a blank line. A single line
 * break is only how the text happens to be wrapped.
 */
function endsSentence(source: string, index: number): boolean {
	const char = source[index];

	return (
		char === '.' ||
		char === '!' ||
		char === '?' ||
		(char === '\n' && (source[index - 1] === '\n' || source[index + 1] === '\n'))
	);
}

/** The sentence of `source` that holds the text from `start` to `end`, on one line. */
export function sentenceAround(source: string, start: number, end: number): string {
	let left = start;
	while (left > 0 && !endsSentence(source, left - 1)) {
		left--;
	}

	let right = end;
	while (right < source.length && !endsSentence(source, right)) {
		right++;
	}

	// Keep the mark that ends the sentence.
	return source
		.slice(left, right + 1)
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, MAX_EXAMPLE_LENGTH);
}

/** A word without a possessive ending, so `Gatsby's` counts as `Gatsby`. */
function withoutPossessive(word: string): string {
	return word.replace(/['’]s$/, '');
}

async function findUnknownWords(
	source: string,
	createLinter: LinterFactory,
	dialect: Dialect,
	options: LintOptions,
): Promise<{ unknownWords: UnknownWord[]; spellingLints: number }> {
	const linter = createLinter(dialect);

	try {
		// Without `dedup`, a word that another rule also flags still counts as unknown.
		const organized = await linter.organizedLints(source, { ...options, dedup: false });
		const lints = organized[SPELL_CHECK] ?? [];
		const words = new Map<string, UnknownWord>();

		for (const lint of lints) {
			const word = withoutPossessive(lint.get_problem_text());
			const known = words.get(word);

			if (known) {
				known.count++;
			} else {
				const span = lint.span();
				words.set(word, { word, count: 1, example: sentenceAround(source, span.start, span.end) });
			}
		}

		return { unknownWords: [...words.values()], spellingLints: lints.length };
	} finally {
		await linter.dispose();
	}
}

/**
 * Find what Harper already knows about the source, without a language model.
 *
 * The words Harper's dictionary lacks are the only ones a pack's dictionary may gain, so
 * a model can never add a word that isn't in the author's text.
 *
 * `dialects` lists the dialects to try, the most likely first: a tie goes to the earlier.
 */
export async function runPrepass(
	source: string,
	createLinter: LinterFactory,
	dialects: Dialect[],
	options: LintOptions = {},
): Promise<Prepass> {
	// All at once: in a browser each linter has a thread of its own.
	const found = await Promise.all(
		dialects.map(async (dialect) => ({
			dialect,
			...(await findUnknownWords(source, createLinter, dialect, options)),
		})),
	);

	let best: Prepass | undefined;

	for (const candidate of found) {
		if (!best || candidate.spellingLints < best.spellingLints) {
			best = candidate;
		}
	}

	if (!best) {
		throw new Error('The pre-pass needs at least one dialect to try.');
	}

	return best;
}
