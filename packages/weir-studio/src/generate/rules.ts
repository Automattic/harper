import type { GeneratedRule, Preference, PreferenceKind, Rejection, Term } from './types.ts';

/** Words the Weir parser reads as something other than a literal word. */
const RESERVED_WORDS = new Set([
	'ADJ',
	'ADP',
	'ADV',
	'AUX',
	'CCONJ',
	'DET',
	'INTJ',
	'NOUN',
	'NUM',
	'PART',
	'PRON',
	'PROPN',
	'PUNCT',
	'SCONJ',
	'SYM',
	'VERB',
	'X',
	'PROG',
	'NUMBER',
]);

/**
 * Words joined by single spaces, hyphens, apostrophes or periods, with an optional final
 * period. Every such phrase means the same to the Weir parser as it does in prose.
 */
const PLAIN_PHRASE = /^[\p{L}\p{N}]+(?:[ '’.-][\p{L}\p{N}]+)*\.?$/u;

const LINT_KINDS: Record<PreferenceKind, string> = {
	spelling: 'Spelling',
	hyphenation: 'Punctuation',
	capitalization: 'Capitalization',
	wordChoice: 'WordChoice',
	punctuation: 'Punctuation',
};

/** Characters that end a Weir string, or that Weir would keep as a stray backslash. */
const UNQUOTABLE = /["“”\\]/;

const MAX_TESTS = 5;

function isPlainPhrase(phrase: string): boolean {
	return PLAIN_PHRASE.test(phrase) && !phrase.split(/[ '’.-]/).some((w) => RESERVED_WORDS.has(w));
}

function escapeRegExp(text: string): string {
	return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** Matches `phrase` where it stands as words of its own, not inside a longer word. */
function wholePhrase(phrase: string): RegExp {
	return new RegExp(`(?<![\\p{L}\\p{N}])${escapeRegExp(phrase)}(?![\\p{L}\\p{N}])`, 'gu');
}

/** Sentences of `source` that use `phrase` exactly once and can sit inside a Weir string. */
function findExamples(source: string, phrase: string): string[] {
	return (
		source
			.split(/\n\s*\n/)
			// A single line break is only how the text happens to be wrapped.
			.flatMap((paragraph) => paragraph.replace(/\s+/g, ' ').match(/[^.!?]+[.!?]?/g) ?? [])
			.map((sentence) => sentence.trim())
			.filter(
				(sentence) =>
					sentence.length <= 200 &&
					!UNQUOTABLE.test(sentence) &&
					(sentence.match(wholePhrase(phrase)) ?? []).length === 1,
			)
	);
}

function listForms(forms: string[]): string {
	return forms.map((form) => `\`${form}\``).join(', ');
}

/** A rule name made from the letters and digits of `phrase`, such as `UseWestEgg`. */
function nameRule(phrase: string, taken: Set<string>): string {
	const words = phrase.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
	const base = `Use${words.map((word) => word[0].toUpperCase() + word.slice(1)).join('')}`;

	let name = base;
	for (let suffix = 2; taken.has(name); suffix++) {
		name = `${base}${suffix}`;
	}

	taken.add(name);
	return name;
}

function invalid(prefer: string, detail: string): Rejection {
	return { name: prefer, reason: 'invalid', detail };
}

/**
 * Write the Weir rule that corrects the other forms of a preference to the author's form.
 *
 * The rule's tests are the author's own sentences where there are any, so that the pack
 * keeps proving itself against the source wherever it is installed.
 */
export function buildRule(
	preference: Preference,
	source: string,
	taken: Set<string>,
): GeneratedRule | Rejection {
	const { prefer, kind } = preference;

	if (!isPlainPhrase(prefer)) {
		return invalid(prefer, 'The preferred form has characters a rule cannot match.');
	}
	if (!preference.stated && !source.includes(prefer)) {
		return invalid(prefer, 'The preferred form does not appear in the source text.');
	}

	// A lowercase form is replaced in the case of what it replaces, so that it can start a
	// sentence. A form with capitals, such as a name, is always written exactly.
	const exact = prefer !== prefer.toLowerCase();
	const sameWords = (form: string) => form.toLowerCase() === prefer.toLowerCase();

	const candidates = preference.insteadOf
		.map((form) => form.trim().replace(/\s+/g, ' '))
		.filter((form) => isPlainPhrase(form) && form !== prefer);

	// Weir ignores case when it matches, and passes over text that is already written as
	// the replacement. So an exact rule can correct the capitals of its own words, and a
	// rule that follows the case of what it replaces cannot.
	const insteadOf = [
		...new Set(
			candidates
				.map((form) => (exact ? form : form.toLowerCase()))
				.filter((form) => exact || !sameWords(form)),
		),
	];

	if (!insteadOf.length) {
		return invalid(
			prefer,
			candidates.some(sameWords)
				? 'A rule cannot lower capitals, because it would also lower them at the start of a sentence.'
				: 'None of the other forms can be matched by a rule.',
		);
	}

	const example = findExamples(source, prefer)[0] ?? `They wrote ${prefer} again.`;
	const tests = insteadOf
		.slice(0, MAX_TESTS)
		.map((form) => `test "${example.replace(wholePhrase(prefer), form)}" "${example}"`);

	// Forms that differ only in their capitals are one expression to Weir.
	const matched = insteadOf.filter(
		(form, index) =>
			insteadOf.findIndex((other) => other.toLowerCase() === form.toLowerCase()) === index,
	);
	const alternatives = matched.map((form) => `(${form})`);
	const expression = alternatives.length === 1 ? alternatives[0] : `[${alternatives.join(', ')}]`;

	const lines = [
		`expr main ${expression}`,
		'',
		`let message "Write this as \`${prefer}\`."`,
		`let description "Corrects ${listForms(insteadOf)} to \`${prefer}\`, the form this pack's author uses."`,
		`let kind "${LINT_KINDS[kind]}"`,
		`let becomes "${prefer}"`,
		`let strategy "${exact ? 'Exact' : 'MatchCase'}"`,
		'',
		...tests,
		`allows "${example}"`,
		'',
	];

	return {
		name: nameRule(prefer, taken),
		source: lines.join('\n'),
		preference: { ...preference, insteadOf },
	};
}

/**
 * The parts of Harper's dictionary annotations that a generated dictionary uses.
 *
 * A pack carries its own annotations, so these stay valid if Harper renames its own.
 */
const ANNOTATIONS = {
	affixes: {
		g: {
			'#': "-'s possessive suffix",
			kind: 'suffix',
			cross_product: true,
			replacements: [{ remove: '', add: "'s", condition: '.' }],
			target: [{ metadata: { noun: { is_possessive: true } } }],
			base_metadata: { noun: {} },
		},
	},
	properties: {
		O: { '#': 'proper noun property', propagate: true, metadata: { noun: { is_proper: true } } },
		N: { '#': 'noun property', metadata: { noun: {} } },
		V: { '#': 'verb property', metadata: { verb: {} } },
		J: { '#': 'adjective property', metadata: { adjective: {} } },
		R: { '#': 'adverb property', metadata: { adverb: {} } },
		// Harper knows some words only as another dialect's spelling, such as `centre` in
		// American English. An author who writes one means it whatever Harper is set to.
		A: {
			'#': 'every dialect property',
			metadata: { dialects: 'AMERICAN | BRITISH | AUSTRALIAN | CANADIAN | INDIAN' },
		},
	},
};

const DICTIONARY_FLAGS: Record<Term['partOfSpeech'], string> = {
	properNoun: 'OgA',
	noun: 'NgA',
	verb: 'VA',
	adjective: 'JA',
	adverb: 'RA',
	other: 'A',
};

/** The two files that make up a pack's dictionary, or nothing if there are no terms. */
export function buildDictionary(terms: Term[]): Map<string, string> {
	if (!terms.length) {
		return new Map();
	}

	const entries = terms
		.map(({ word, partOfSpeech }) => `${word}/${DICTIONARY_FLAGS[partOfSpeech]}`)
		.sort();

	return new Map([
		['dictionary.dict', `${entries.length}\n${entries.join('\n')}\n`],
		['annotations.json', JSON.stringify(ANNOTATIONS, null, '\t')],
	]);
}
