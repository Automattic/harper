import type { GeneratedRule, PreferenceKind } from './types.ts';

/** One way of writing something that can be written several ways. */
type Variant = {
	/** This variant's part of a rule name. */
	name: string;
	/** How a message names the variant, to complete "Use ...". */
	label: string;
	/** Finds each use of the variant in running text. */
	pattern: RegExp;
	/**
	 * A Weir expression that selects the characters that make this variant what it is.
	 * Missing where Harper cannot match the variant, which can then only be corrected to.
	 */
	expression?: string;
	/** What the selected characters of another variant become when this one is the author's. */
	text: string;
};

/** The variants of one habit. An author who keeps to one of them wants the others caught. */
type Habit = {
	kind: PreferenceKind;
	/** Expressions the variants refer to. */
	definitions?: string[];
	variants: Variant[];
	/** A plain sentence that uses a variant once, for the rule's tests and the review list. */
	sentence: (text: string) => string;
	/** The part of that sentence that shows the variant, for the review list. */
	sample: (text: string) => string;
};

/** A letter or a digit, which is what stands on either side of a dash between words. */
const W = '[\\p{L}\\p{N}]';
/**
 * Any word or number, as Weir can ask for one. A dash that ends a line of speech has a
 * quotation mark beside it, and closing up or spacing out that dash would be wrong.
 */
const WORD =
	'expr word [NOUN, PROPN, VERB, ADJ, ADV, PRON, DET, ADP, AUX, CCONJ, SCONJ, PART, INTJ, NUM, NUMBER]';

function between(mark: string): RegExp {
	return new RegExp(`(?<=${W})${mark}(?=${W})`, 'gu');
}

const HABITS: Habit[] = [
	{
		kind: 'punctuation',
		definitions: [WORD],
		sentence: (text) => `The door opened${text}and then it closed.`,
		sample: (text) => `word${text}word`,
		variants: [
			{
				name: 'EmDash',
				label: 'an em dash with no spaces around it',
				pattern: between('—'),
				expression: '<(@word(—)@word), (—)>',
				text: '—',
			},
			{
				name: 'SpacedEmDash',
				label: 'an em dash with a space on each side',
				pattern: between(' — '),
				expression: '( )—( )',
				text: ' — ',
			},
			{
				name: 'SpacedEnDash',
				label: 'an en dash with a space on each side',
				pattern: between(' – '),
				expression: '( )–( )',
				text: ' – ',
			},
			{
				name: 'DoubleHyphen',
				label: 'two hyphens with no spaces around them',
				pattern: between('--'),
				expression: '<(@word(--)@word), (--)>',
				text: '--',
			},
			{
				name: 'SpacedDoubleHyphen',
				label: 'two hyphens with a space on each side',
				pattern: between(' -- '),
				expression: '( )--( )',
				text: ' -- ',
			},
		],
	},
	{
		kind: 'punctuation',
		sentence: (text) => `Sales rose 10${text} last year.`,
		sample: (text) => `10${text}`,
		variants: [
			{
				name: 'PercentSign',
				label: 'a percent sign straight after the number',
				pattern: /(?<=\d)%/g,
				expression: '<(NUMBER%), %>',
				text: '%',
			},
			{
				name: 'SpacedPercentSign',
				label: 'a percent sign with a space before it',
				pattern: /(?<=\d) %/g,
				expression: '<(NUMBER %), (( )%)>',
				text: ' %',
			},
			{
				name: 'Percent',
				label: 'the word `percent`',
				pattern: /(?<=\d) percent\b/gi,
				expression: '<(NUMBER percent), (( )percent)>',
				text: ' percent',
			},
			{
				name: 'PerCent',
				label: 'the words `per cent`',
				pattern: /(?<=\d) per cent\b/gi,
				expression: '<(NUMBER per cent), (( )per cent)>',
				text: ' per cent',
			},
		],
	},
	{
		kind: 'punctuation',
		sentence: (text) => `He waited${text} and then he left.`,
		sample: (text) => `waited${text}`,
		variants: [
			{
				name: 'EllipsisCharacter',
				label: 'the ellipsis character',
				pattern: /…/g,
				expression: '…',
				text: '…',
			},
			{
				// Harper reads three periods as the ends of sentences, so no rule can match them.
				name: 'ThreePeriods',
				label: 'three periods',
				pattern: /(?<!\.)\.\.\.(?!\.)/g,
				text: '...',
			},
		],
	},
];

/** How many times the author must use a variant before it counts as a habit. */
const MIN_USES = 2;
/** The share of all uses the variant must have. Below this the author has no one habit. */
const MIN_SHARE = 0.9;

function countUses(source: string, variant: Variant): number {
	return source.match(variant.pattern)?.length ?? 0;
}

/**
 * Write a rule for each punctuation or number habit the author keeps to.
 *
 * No model is asked: a habit is counted in the text itself. Its rule corrects the other
 * ways of writing the same thing, leaving out any the author also uses now and then.
 */
export function buildHabitRules(source: string, taken: Set<string>): GeneratedRule[] {
	const rules: GeneratedRule[] = [];

	for (const habit of HABITS) {
		const uses = habit.variants.map((variant) => countUses(source, variant));
		const total = uses.reduce((sum, count) => sum + count, 0);
		const most = Math.max(...uses);

		if (most < MIN_USES || most / total < MIN_SHARE) {
			continue;
		}

		const preferred = habit.variants[uses.indexOf(most)];
		const others = habit.variants.filter(
			(variant, index) => variant !== preferred && variant.expression && uses[index] === 0,
		);
		const name = `Use${preferred.name}`;

		if (!others.length || taken.has(name)) {
			continue;
		}
		taken.add(name);

		const alternatives = others.map((other) => `(${other.expression})`);
		const expression = alternatives.length === 1 ? alternatives[0] : `[${alternatives.join(', ')}]`;
		const right = habit.sentence(preferred.text);

		const lines = [
			...(habit.definitions ?? []),
			`expr main ${expression}`,
			'',
			`let message "Use ${preferred.label}."`,
			`let description "Corrects other ways of writing this to ${preferred.label}, as this pack's author writes it."`,
			'let kind "Punctuation"',
			`let becomes "${preferred.text}"`,
			'let strategy "Exact"',
			'',
			...others.map((other) => `test "${habit.sentence(other.text)}" "${right}"`),
			`allows "${right}"`,
			'',
		];

		rules.push({
			name,
			source: lines.join('\n'),
			preference: {
				prefer: habit.sample(preferred.text),
				insteadOf: others.map((other) => habit.sample(other.text)),
				kind: habit.kind,
			},
		});
	}

	return rules;
}
