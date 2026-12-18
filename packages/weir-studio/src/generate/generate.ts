import { Dialect, type LintOptions, packWeirpackFiles } from 'harper.js';
import { extractFindings } from './extract.ts';
import { gateRules } from './gate.ts';
import { buildHabitRules } from './habits.ts';
import { runPrepass } from './prepass.ts';
import { buildDictionary, buildRule } from './rules.ts';
import type {
	Findings,
	GeneratedRule,
	InferenceProvider,
	LinterFactory,
	Rejection,
	Term,
	UnknownWord,
} from './types.ts';

/** The dialects to try, the most common first: a tie goes to the earlier. */
const DIALECTS = [
	Dialect.American,
	Dialect.British,
	Dialect.Australian,
	Dialect.Canadian,
	Dialect.Indian,
];

export type GenerateOptions = {
	source: string;
	/**
	 * What the author wants known about their writing that the source may not show. The
	 * model reads it with the source, and a preference it states is kept on the author's word.
	 */
	notes?: string;
	provider: InferenceProvider;
	createLinter: LinterFactory;
	/** The pack's manifest. Harper requires `author`, `version`, `description` and `license`. */
	manifest: Record<string, unknown>;
	lintOptions?: LintOptions;
	onProgress?: (message: string) => void;
};

export type LintCounts = {
	total: number;
	spelling: number;
};

/** What the generator did, for the author to review and for comparing one model with another. */
export type GenerateReport = {
	dialect: string;
	unknownWords: number;
	findings: Findings;
	/** The rules that made it into the pack. */
	rules: string[];
	rejected: Rejection[];
	/** What Harper reports in the source text without the pack. */
	lintsBefore: LintCounts;
	/** What Harper reports in the source text with the pack loaded. */
	lintsAfter: LintCounts;
};

export type GeneratedPack = {
	/** The files of the pack, by name, ready for `packWeirpackFiles`. */
	files: Map<string, string>;
	/** The rules in the pack, for showing the author what each one does. */
	rules: GeneratedRule[];
	report: GenerateReport;
};

/**
 * Put a pack together from the terms and rules the author wants in it.
 *
 * The author may leave out some of what was found, so this is separate from finding it.
 */
export function assemblePack(
	manifest: Record<string, unknown>,
	terms: Term[],
	rules: GeneratedRule[],
): Map<string, string> {
	return new Map<string, string>([
		['manifest.json', JSON.stringify(manifest, null, '\t')],
		...buildDictionary(terms),
		...rules.map((rule): [string, string] => [`${rule.name}.weir`, rule.source]),
	]);
}

function isRule(result: GeneratedRule | Rejection): result is GeneratedRule {
	return 'source' in result;
}

/** How many problems Harper reports in the source, and how many of them are spellings. */
async function countLints(
	source: string,
	createLinter: LinterFactory,
	dialect: Dialect,
	options: LintOptions,
	pack?: Uint8Array,
): Promise<LintCounts> {
	const linter = createLinter(dialect);

	try {
		if (pack) {
			const failures = await linter.loadWeirpackFromBytes(pack);
			if (failures) {
				throw new Error(`The finished pack fails its own tests: ${JSON.stringify(failures)}`);
			}
		}

		const lints = await linter.lint(source, options);

		return {
			total: lints.length,
			spelling: lints.filter((lint) => lint.lint_kind() === 'Spelling').length,
		};
	} finally {
		await linter.dispose();
	}
}

/**
 * Generate a Weirpack from a sample of an author's writing.
 *
 * Harper does everything it can alone: it finds the words it doesn't know before the model
 * is asked anything, and it tries every rule before the author sees one. The model only
 * says which unknown words the author meant, and which forms the author prefers.
 */
export async function generateWeirpack(options: GenerateOptions): Promise<GeneratedPack> {
	const { source, provider, createLinter, manifest } = options;
	const notes = options.notes?.trim() ?? '';
	const lintOptions = options.lintOptions ?? {};
	const progress = options.onProgress ?? (() => {});

	progress('Checking the text with Harper.');
	const prepass = await runPrepass(source, createLinter, DIALECTS, lintOptions);
	const dialectName = Dialect[prepass.dialect];

	progress('Asking the language model what is particular to the text.');
	// A word in the note may join the dictionary on the same terms as one in the source:
	// Harper must not know it, and the model must take it for the author's.
	const noteWords: UnknownWord[] = notes
		? (await runPrepass(notes, createLinter, [prepass.dialect])).unknownWords
		: [];

	const found = await extractFindings(
		source,
		prepass.unknownWords,
		dialectName,
		provider,
		(done, total) => progress(`The model has read part ${done} of ${total}.`),
		notes,
		noteWords,
	);
	const findings: Findings = {
		...found,
		preferences: found.preferences.map((preference) => ({
			...preference,
			stated: notes.includes(preference.prefer),
		})),
	};

	progress('Writing and testing rules.');
	const taken = new Set<string>();
	const built = findings.preferences.map((preference) => buildRule(preference, source, taken));
	const unbuildable = built.filter((result): result is Rejection => !isRule(result));
	// Habits of punctuation are counted in the text itself, and tested like the rest.
	const habits = buildHabitRules(source, taken);
	const gate = await gateRules(
		[...built.filter(isRule), ...habits],
		source,
		createLinter,
		lintOptions,
	);

	const files = assemblePack(manifest, findings.terms, gate.passed);

	progress('Checking the finished pack.');
	const pack = packWeirpackFiles(files);

	const [lintsBefore, lintsAfter] = await Promise.all([
		countLints(source, createLinter, prepass.dialect, lintOptions),
		countLints(source, createLinter, prepass.dialect, lintOptions, pack),
	]);

	return {
		files,
		rules: gate.passed,
		report: {
			dialect: dialectName,
			unknownWords: prepass.unknownWords.length,
			findings,
			rules: gate.passed.map((rule) => rule.name),
			rejected: [...unbuildable, ...gate.rejected],
			lintsBefore,
			lintsAfter,
		},
	};
}
