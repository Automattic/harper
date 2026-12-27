import type { Dialect, Lint, Suggestion, Linter as WasmLinter } from 'harper-wasm';
import { Language } from 'harper-wasm';
import LazyPromise from 'p-lazy';
import type { SuperBinaryModule } from './BinaryModule';
import type Linter from './Linter';
import type { LinterInit, WeirpackTestFailures } from './Linter';
import type { LintConfig, LintOptions, StructuredLintConfig } from './main';

type WasmLintArgs = [string, Language, boolean, string | undefined, boolean, boolean];

function toWasmLanguage(language: LintOptions['language']): Language {
	switch (language) {
		case 'plaintext':
			return Language.Plain;
		case 'typst':
			return Language.Typst;
		case 'markdown':
		case undefined:
			return Language.Markdown;
		default:
			console.warn(`Unknown Harper language '${String(language)}'; using markdown.`);
			return Language.Markdown;
	}
}

function toWasmLintArgs(text: string, options?: LintOptions): WasmLintArgs {
	return [
		text,
		toWasmLanguage(options?.language),
		options?.forceAllHeadings ?? false,
		options?.regex_mask,
		options?.dedup ?? true,
		options?.isolateEnglish ?? false,
	];
}

/** A Linter that runs in the current JavaScript context (meaning it is allowed to block the event loop).
 * See the interface definition for more details. */
export default class LocalLinter implements Linter {
	binary: SuperBinaryModule;
	private inner: Promise<WasmLinter>;
	private disposed = false;

	constructor(init: LinterInit) {
		this.binary = init.binary as SuperBinaryModule;
		this.binary.setup();
		this.inner = this.createInner(init.dialect);
	}

	private createInner(dialect?: Dialect): Promise<WasmLinter> {
		return LazyPromise.from(async () => {
			await this.binary.setup();
			return this.binary.createLinter(dialect);
		});
	}

	async setup(): Promise<void> {
		await this.lint('', { language: 'plaintext' });

		const exported = await this.exportIgnoredLints();
		await this.importIgnoredLints(exported);
	}

	async lint(text: string, options?: LintOptions): Promise<Lint[]> {
		const inner = await this.inner;
		return inner.lint(...toWasmLintArgs(text, options));
	}

	async organizedLints(text: string, options?: LintOptions): Promise<Record<string, Lint[]>> {
		const inner = await this.inner;
		const lintGroups = inner.organized_lints(...toWasmLintArgs(text, options));

		const output: Record<string, Lint[]> = {};

		for (const group of lintGroups) {
			output[group.group] = group.lints;
			group.free();
		}

		return output;
	}

	async applySuggestion(text: string, lint: Lint, suggestion: Suggestion): Promise<string> {
		const inner = await this.inner;
		return inner.apply_suggestion(text, lint, suggestion);
	}

	async isLikelyEnglish(text: string): Promise<boolean> {
		const inner = await this.inner;
		return inner.is_likely_english(text);
	}

	async isolateEnglish(text: string): Promise<string> {
		const inner = await this.inner;
		return inner.isolate_english(text);
	}

	async getLintConfig(): Promise<LintConfig> {
		const inner = await this.inner;
		return inner.get_lint_config_as_object();
	}

	async getDefaultLintConfigAsJSON(): Promise<string> {
		return await this.binary.getDefaultLintConfigAsJSON();
	}

	async getDefaultLintConfig(): Promise<LintConfig> {
		return await this.binary.getDefaultLintConfig();
	}

	async getStructuredLintConfig(): Promise<StructuredLintConfig> {
		const inner = await this.inner;
		return inner.get_structured_lint_config_as_object();
	}

	async getStructuredLintConfigJSON(): Promise<string> {
		const inner = await this.inner;
		return inner.get_structured_lint_config_as_json();
	}

	async setLintConfig(config: LintConfig): Promise<void> {
		const inner = await this.inner;
		inner.set_lint_config_from_object(config);
	}

	async getLintConfigAsJSON(): Promise<string> {
		const inner = await this.inner;
		return inner.get_lint_config_as_json();
	}

	async setLintConfigWithJSON(config: string): Promise<void> {
		const inner = await this.inner;
		inner.set_lint_config_from_json(config);
	}

	async toTitleCase(text: string): Promise<string> {
		return await this.binary.toTitleCase(text);
	}

	async getLintDescriptions(): Promise<Record<string, string>> {
		const inner = await this.inner;
		return inner.get_lint_descriptions_as_object();
	}

	async getLintDescriptionsAsJSON(): Promise<string> {
		const inner = await this.inner;
		return inner.get_lint_descriptions_as_json();
	}

	async getLintDescriptionsHTML(): Promise<Record<string, string>> {
		const inner = await this.inner;
		return inner.get_lint_descriptions_html_as_object();
	}

	async getLintDescriptionsHTMLAsJSON(): Promise<string> {
		const inner = await this.inner;
		return inner.get_lint_descriptions_html_as_json();
	}

	async ignoreLint(source: string, lint: Lint): Promise<void> {
		return await this.ignoreLints(source, [lint]);
	}

	async ignoreLints(source: string, lints: Lint[]): Promise<void> {
		const inner = await this.inner;
		inner.ignore_lints(source, lints);
	}

	async ignoreLintHash(hash: bigint): Promise<void> {
		const inner = await this.inner;
		inner.ignore_hashes(new BigUint64Array([hash]));
	}

	async exportIgnoredLints(): Promise<string> {
		const inner = await this.inner;
		return inner.export_ignored_lints();
	}

	async importIgnoredLints(json: string): Promise<void> {
		const inner = await this.inner;
		inner.import_ignored_lints(json);
	}

	async contextHash(source: string, lint: Lint): Promise<bigint> {
		const inner = await this.inner;
		return inner.context_hash(source, lint);
	}

	/** {@inheritDoc Linter.contextHashes} */
	async contextHashes(source: string, lints: readonly Lint[]): Promise<bigint[]> {
		const inner = await this.inner;
		// The WASM binding takes ownership of every lint passed to it.
		const copies = lints.map((lint) => lint.clone());
		return Array.from(inner.context_hashes(source, copies));
	}

	async clearIgnoredLints(): Promise<void> {
		const inner = await this.inner;
		inner.clear_ignored_lints();
	}

	async clearWords(): Promise<void> {
		const inner = await this.inner;

		return inner.clear_words();
	}

	async importWords(words: string[]): Promise<void> {
		const inner = await this.inner;

		return inner.import_words(words);
	}

	async exportWords(): Promise<string[]> {
		const inner = await this.inner;

		return inner.export_words();
	}

	async getDialect(): Promise<Dialect> {
		const inner = await this.inner;

		return inner.get_dialect();
	}

	async setDialect(dialect: Dialect): Promise<void> {
		const inner = await this.inner;

		if (inner.get_dialect() !== dialect) {
			inner.free();
			this.inner = this.createInner(dialect);
		}

		return Promise.resolve();
	}

	async summarizeStats(start?: bigint, end?: bigint): Promise<any> {
		const inner = await this.inner;
		return inner.summarize_stats(start, end);
	}

	async generateStatsFile(): Promise<string> {
		const inner = await this.inner;
		return inner.generate_stats_file();
	}

	async importStatsFile(statsFile: string): Promise<void> {
		const inner = await this.inner;
		return inner.import_stats_file(statsFile);
	}

	/**
	 * Load a Weirpack from a Blob.
	 *
	 * Returns `undefined` if tests pass and rules are imported, otherwise returns
	 * the Weirpack test failures.
	 */
	async loadWeirpackFromBlob(blob: Blob): Promise<WeirpackTestFailures | undefined> {
		const bytes = new Uint8Array(await blob.arrayBuffer());
		return this.loadWeirpackFromBytes(bytes);
	}

	/**
	 * Load a Weirpack from a byte array.
	 *
	 * Returns `undefined` if tests pass and rules are imported, otherwise returns
	 * the Weirpack test failures.
	 */
	async loadWeirpackFromBytes(
		bytes: Uint8Array | number[],
	): Promise<WeirpackTestFailures | undefined> {
		const inner = await this.inner;
		const data = bytes instanceof Uint8Array ? bytes : Uint8Array.from(bytes);
		const result = (
			inner as unknown as { import_weirpack: (input: Uint8Array) => unknown }
		).import_weirpack(data);
		return result as WeirpackTestFailures | undefined;
	}

	async dispose(): Promise<void> {
		if (this.disposed) {
			return;
		}

		this.disposed = true;
		const inner = await this.inner;
		inner.free();
	}
}
