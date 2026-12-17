import type { Dialect, Linter } from 'harper.js';

/** One request to a language model. Every provider answers this same shape. */
export type InferenceRequest = {
	system: string;
	prompt: string;
	/** A JSON Schema the answer must follow. */
	schema: Record<string, unknown>;
	maxOutputTokens: number;
};

/**
 * Answers an {@link InferenceRequest} with parsed JSON.
 *
 * The generator never trusts the answer to follow the schema: it checks every field
 * itself, so a weaker model costs quality rather than correctness.
 */
export type InferenceProvider = (request: InferenceRequest) => Promise<unknown>;

/** Makes a linter that has nothing loaded into it yet. */
export type LinterFactory = (dialect?: Dialect) => Linter;

export type PartOfSpeech = 'properNoun' | 'noun' | 'verb' | 'adjective' | 'adverb' | 'other';

/** A word in the source text that Harper's dictionary does not know. */
export type UnknownWord = {
	word: string;
	count: number;
	/** A sentence from the source that uses the word. */
	example: string;
};

/** An unknown word the author meant, to be added to the pack's dictionary. */
export type Term = {
	word: string;
	partOfSpeech: PartOfSpeech;
};

export type PreferenceKind =
	| 'spelling'
	| 'hyphenation'
	| 'capitalization'
	| 'wordChoice'
	| 'punctuation';

/** A form the author uses, and the forms it should replace. */
export type Preference = {
	prefer: string;
	insteadOf: string[];
	kind: PreferenceKind;
	/**
	 * The author said this themselves, in a note or by adding it by hand. The source text
	 * is then no evidence against it: the form need not appear there, and where the other
	 * forms do, they are the slips the author wants caught.
	 */
	stated?: boolean;
};

/** What the model found in the source text, after the generator checked it. */
export type Findings = {
	terms: Term[];
	/** Unknown words the model took for mistakes in the source. */
	typos: string[];
	preferences: Preference[];
};

export type GeneratedRule = {
	/** The rule's name, which is also its file name without `.weir`. */
	name: string;
	source: string;
	preference: Preference;
};

export type Rejection = {
	name: string;
	reason: 'invalid' | 'compile' | 'tests' | 'firesOnSource';
	detail: string;
};
