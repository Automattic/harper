import type { Dialect, Lint, Suggestion } from 'harper-wasm';
import type { BinaryModule } from './BinaryModule';
import type { LintConfig, LintOptions, StructuredLintConfig } from './main';
import type Summary from './Summary';

export interface WeirpackTestFailure {
	expected: string;
	got: string;
}

export type WeirpackTestFailures = Record<string, WeirpackTestFailure[]>;

/** An interface for an object that can perform linting actions. */
export default interface Linter {
	/** Complete any setup that is necessary before linting. This may include downloading and compiling the WebAssembly binary.
	 * This setup will complete when needed regardless of whether you call this function.
	 * This function exists to allow you to do this work when it is of least impact to the user experiences (i.e. while you're loading something else). */
	setup(): Promise<void>;

	/** Lint the provided text. */
	lint(text: string, options?: LintOptions): Promise<Lint[]>;

	/** Lint the provided text, maintaining the relationship with the source rule. */
	organizedLints(text: string, options?: LintOptions): Promise<Record<string, Lint[]>>;

	/** Apply a suggestion from a lint to text, returning the changed text. */
	applySuggestion(text: string, lint: Lint, suggestion: Suggestion): Promise<string>;

	/** Determine if the provided text is likely to be intended to be English.
	 * The algorithm can be described as "proof of concept" and as such does not work terribly well.*/
	isLikelyEnglish(text: string): Promise<boolean>;

	/** Determine which parts of a given string are intended to be English, returning those bits.
	 * The algorithm can be described as "proof of concept" and as such does not work terribly well.*/
	isolateEnglish(text: string): Promise<string>;

	/** Get the linter's current configuration. */
	getLintConfig(): Promise<LintConfig>;

	/** Get the default (unset) linter configuration as JSON.
	 * This method does not affect the caller's lint configuration, nor does it return the current one. */
	getDefaultLintConfigAsJSON(): Promise<string>;

	/** Get the default (unset) linter configuration.
	 * This method does not affect the caller's lint configuration, nor does it return the current one. */
	getDefaultLintConfig(): Promise<LintConfig>;

	/** Get the linter's current structured configuration.
	 * This is intended for organizing and rendering settings UIs.
	 * Persisted config changes must still be applied through the flat `setLintConfig` API. */
	getStructuredLintConfig(): Promise<StructuredLintConfig>;

	/** Get the linter's current structured configuration as JSON.
	 * This is a presentation-oriented view over the underlying flat config.
	 * Persisted config changes must still be applied through the flat `setLintConfig` API. */
	getStructuredLintConfigJSON(): Promise<string>;

	/** Set the linter's current configuration. */
	setLintConfig(config: LintConfig): Promise<void>;

	/** Get the linter's current configuration as JSON. */
	getLintConfigAsJSON(): Promise<string>;

	/** Set the linter's current configuration from JSON. */
	setLintConfigWithJSON(config: string): Promise<void>;

	/** Get the linting rule descriptions as a JSON map, formatted in Markdown. */
	getLintDescriptionsAsJSON(): Promise<string>;

	/** Get the linting rule descriptions as an object, formatted in Markdown. */
	getLintDescriptions(): Promise<Record<string, string>>;

	/** Get the linting rule descriptions as a JSON map, formatted in HTML.
	 * Wraps the function on the BinaryModule by the same name. */
	getLintDescriptionsHTMLAsJSON(): Promise<string>;

	/** Get the linting rule descriptions as an object, formatted in HTML.
	 * Wraps the function on the BinaryModule by the same name. */
	getLintDescriptionsHTML(): Promise<Record<string, string>>;

	/** Convert a string to Chicago-style title case. 
	 Wraps the function on the BinaryModule by the same name. */
	toTitleCase(text: string): Promise<string>;

	/** Release resources held by this linter instance. */
	dispose(): Promise<void>;

	/** Ignore future instances of a lint from a previous linting run in future invocations. */
	ignoreLint(source: string, lint: Lint): Promise<void>;

	/** Ignore future instances of lints from a previous linting run in future invocations. */
	ignoreLints(source: string, lints: Lint[]): Promise<void>;

	/** Ignore future instances of a lint from a previous linting run in future invocations using its hash. */
	ignoreLintHash(hash: bigint): Promise<void>;

	/** Export the ignored lints to a JSON list of privacy-respecting hashes. */
	exportIgnoredLints(): Promise<string>;

	/** Import ignored lints from a JSON list to the linter.
	 * This function appends to the existing lints, if any. */
	importIgnoredLints(json: string): Promise<void>;

	/** Produce a context-sensitive hash that represents a lint.  */
	contextHash(source: string, lint: Lint): Promise<bigint>;

	/**
	 * Compute the same hashes as `contextHash`, parsing once per lint language.
	 * Pass the exact source text that produced the lints.
	 * Each input entry has a corresponding hash in the same position, including duplicates.
	 * The supplied lints remain usable after the call.
	 */
	contextHashes?(source: string, lints: readonly Lint[]): Promise<bigint[]>;

	/** Clear records of all previously ignored lints. */
	clearIgnoredLints(): Promise<void>;

	/** Clear the words which have been added to the dictionary. This will not clear words from the curated dictionary. */
	clearWords(): Promise<void>;

	/** Import words into the dictionary. This is a significant operation, so try to batch words. */
	importWords(words: string[]): Promise<void>;

	/** Export all added words from the dictionary. Note that this will NOT export anything from the curated dictionary,
	 * only words from previous calls to `this.importWords`. */
	exportWords(): Promise<string[]>;

	/** Get the dialect of English this linter was constructed for. */
	getDialect(): Promise<Dialect>;

	/** Get the dialect of English this linter was constructed for. */
	setDialect(dialect: Dialect): Promise<void>;

	/** Summarize the linter's usage statistics.
	 * You may optionally pass in a start and/or end time.
	 *
	 * If so, the summary with only include data from _after_ the start time but _before_ the end time. */
	summarizeStats(start?: bigint, end?: bigint): Promise<Summary>;

	/** Generate a statistics log file you can save to permanent storage. */
	generateStatsFile(): Promise<string>;

	/** Import a statistics log file. */
	importStatsFile(statsFile: string): Promise<void>;

	/**
	 * Load a Weirpack from a Blob, merging its rules into the current linter.
	 * Returns `undefined` when the Weirpack tests pass and the rules are imported,
	 * otherwise returns a map of rule names → failing tests so the caller can
	 * surface the broken expectations.
	 */
	loadWeirpackFromBlob(blob: Blob): Promise<WeirpackTestFailures | undefined>;

	/**
	 * Load a Weirpack from an array of bytes, merging its rules into the current linter.
	 * Returns the same failure report structure as `loadWeirpackFromBlob`.
	 */
	loadWeirpackFromBytes(bytes: Uint8Array): Promise<WeirpackTestFailures | undefined>;
}

/** The properties and information needed to construct a Linter. */
export interface LinterInit {
	/** The module or path to the WebAssembly binary. */
	binary: BinaryModule;
	/** The dialect of English Harper should use. If omitted, Harper will default to American English. */
	dialect?: Dialect;
}
