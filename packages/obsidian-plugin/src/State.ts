import type { Extension, StateField } from '@codemirror/state';
import type { Lint, LintConfig, Linter, StructuredLintConfig, Suggestion } from 'harper.js';
import { type Dialect, LocalLinter, SuggestionKind, WorkerLinter } from 'harper.js';
import { slimBinaryInlined } from 'harper.js/slimBinaryInlined';
import { minimatch } from 'minimatch';
import type { MarkdownFileInfo } from 'obsidian';
import { type Action, type DiagnosticsListener, linter } from './lint';
import { lintKindClass } from './lintKindColor';

export type Settings = {
	ignoredLints?: string;
	useWebWorker: boolean;
	dialect?: Dialect;
	lintSettings: LintConfig;
	userDictionary?: string[];
	delay?: number;
	ignoredGlobs?: string[];
	lintEnabled?: boolean;
	regexMask?: string;
	useWebStyleLints?: boolean;
};

/** Resolve inherited rules without replacing an explicit false override. */
export function effectiveLintConfig(defaults: LintConfig, overrides: LintConfig) {
	const effective: Record<string, boolean> = {};
	for (const key of Object.keys(defaults)) {
		effective[key] = overrides[key] ?? defaults[key] ?? false;
	}
	return effective;
}

const DEFAULT_DELAY = -1;

/** The centralized state for the entire Obsidian plugin.
 * Since it also contains most business logic, for testing purpose it should not interact with Obsidian directly.*/
export default class State {
	private harper: Linter;
	private saveData: (data: Settings) => Promise<void>;
	private delay: number;
	private onExtensionChange: () => void;
	private ignoredGlobs?: string[];
	private editorInfoField?: StateField<MarkdownFileInfo>;
	private lintEnabled?: boolean;
	private regexMask?: string;
	private useWebStyleLints = false;

	/** The CodeMirror extension objects that should be inserted by the host. */
	private editorExtensions: Extension[];

	/** @param saveDataCallback A callback which will be used to save data on disk.
	 * @param onExtensionChange A callback this class will run when the extension array is modified.
	 * @param _editorInfoField Provides the active file path for exclusions.
	 * @param ui Optional host hooks for rendering and sidebar updates. */
	constructor(
		saveDataCallback: (data: Settings) => Promise<void>,
		onExtensionChange: () => void,
		_editorInfoField?: StateField<MarkdownFileInfo>,
		private readonly ui: {
			renderHtml?: (html: string) => DocumentFragment;
			onDiagnostics?: DiagnosticsListener;
			onError?: (error: unknown) => void;
		} = {},
	) {
		this.harper = new WorkerLinter({ binary: slimBinaryInlined });
		this.delay = DEFAULT_DELAY;
		this.saveData = saveDataCallback;
		this.onExtensionChange = onExtensionChange;
		this.editorExtensions = [];

		this.editorInfoField = _editorInfoField;
	}

	/** @param save whether to write the settings back to disk. Pass `false` when the settings were just read from disk, to avoid a save loop. */
	public async initializeFromSettings(settings: Settings | null, save = true) {
		if (settings == null) {
			settings = {
				useWebWorker: true,
				lintEnabled: true,
				lintSettings: {},
			};
		}

		const defaultConfig = await this.harper.getDefaultLintConfig();
		for (const key of Object.keys(defaultConfig)) {
			if (settings.lintSettings[key] == undefined) {
				settings.lintSettings[key] = null;
			}
		}

		const oldSettings = await this.getSettings();
		let oldLinter: Linter | undefined;
		if (
			settings.useWebWorker !== oldSettings.useWebWorker ||
			settings.dialect !== oldSettings.dialect
		) {
			const options = { binary: slimBinaryInlined, dialect: settings.dialect };
			const candidate = settings.useWebWorker
				? new WorkerLinter(options)
				: new LocalLinter(options);
			try {
				await configureLinter(candidate, settings);
			} catch (error) {
				await candidate.dispose();
				throw error;
			}
			oldLinter = this.harper;
			this.harper = candidate;
		} else {
			await this.harper.clearIgnoredLints();
			await configureLinter(this.harper, settings);
		}

		this.delay = settings.delay ?? DEFAULT_DELAY;
		this.ignoredGlobs = settings.ignoredGlobs;
		this.lintEnabled = settings.lintEnabled;
		this.regexMask = settings.regexMask;
		this.useWebStyleLints = settings.useWebStyleLints ?? false;

		if (oldLinter) await oldLinter.dispose();

		// Reinitialize it.
		if (this.hasEditorLinter()) {
			await this.disableEditorLinter(false);
			await this.enableEditorLinter(false);
		}

		if (save) {
			await this.saveData(settings);
		}
	}

	/** Construct the linter plugin that actually shows the errors. */
	private constructEditorLinter(): Extension {
		const { renderHtml, onDiagnostics } = this.ui;
		return linter(
			async (view) => {
				const ignoredGlobs = this.ignoredGlobs ?? [];

				if (this.editorInfoField != null) {
					const mdView = view.state.field(this.editorInfoField, false);
					const file = mdView?.file;

					if (file != null) {
						const path = file.path;
						for (const glob of ignoredGlobs) {
							if (minimatch(path, glob)) {
								return [];
							}
						}
					}
				}

				const text = view.state.doc.sliceString(-1);
				const lints = await this.harper.organizedLints(text, { regex_mask: this.regexMask });

				return Object.entries(lints).flatMap(([linterName, lints]) =>
					lints.map((lint) => {
						const span = lint.span();

						const actions: Action[] = lint.suggestions().map((sug): Action => {
							return {
								kind: 'suggestion' as const,
								name:
									sug.kind() == SuggestionKind.Replace
										? sug.get_replacement_text()
										: suggestionToLabel(sug),
								title: suggestionToLabel(sug),
								apply: (view, from, to) => {
									if (sug.kind() === SuggestionKind.Remove) {
										view.dispatch({
											changes: {
												from,
												to,
												insert: '',
											},
											selection: {
												anchor: from,
											},
										});
									} else if (sug.kind() === SuggestionKind.Replace) {
										const replacement = sug.get_replacement_text();
										view.dispatch({
											changes: {
												from,
												to,
												insert: replacement,
											},
											selection: {
												anchor: from + replacement.length,
											},
										});
									} else if (sug.kind() === SuggestionKind.InsertAfter) {
										const replacement = sug.get_replacement_text();
										view.dispatch({
											changes: {
												from: to,
												to,
												insert: replacement,
											},
											selection: {
												anchor: to + replacement.length,
											},
										});
									}
								},
							};
						});

						if (lint.lint_kind() === 'Spelling') {
							const word = lint.get_problem_text();

							actions.push({
								kind: 'dictionary',
								name: '📖',
								title: `Add “${word}” to your dictionary`,
								apply: (view, _from, to) => {
									view.dispatch({
										selection: {
											anchor: to,
										},
									});
									this.addWord(word).catch(this.ui.onError ?? console.error);
								},
							});
						}

						return {
							from: span.start,
							to: span.end,
							source: linterName,
							severity: 'error',
							markClass: `${lintKindClass(lint.lint_kind())} ${this.useWebStyleLints ? 'harper-web-style' : 'harper-squiggly-style'}`,
							title: lint.lint_kind_pretty(),
							message: lint.message(),
							renderMessage: renderHtml ? () => renderHtml(lint.message_html()) : undefined,
							ignore: async () => {
								await this.ignoreLints(text, [lint]);
							},
							disable: async () => {
								const lintConfig = await this.harper.getLintConfig();
								lintConfig[linterName] = false;
								await this.harper.setLintConfig(lintConfig);

								await this.reinitialize();
							},

							actions,
						};
					}),
				);
			},
			{
				delay: this.delay,
				onDiagnostics,
			},
		);
	}

	/** Import the word before taking the settings snapshot that persists the dictionary. */
	public async addWord(word: string) {
		await this.harper.importWords([word]);
		await this.reinitialize();
	}

	/** Use this method instead of interacting with the linter directly. */
	public async ignoreLints(text: string, lints: Lint[]) {
		for (const lint of lints) {
			await this.harper.ignoreLint(text, lint);
		}

		await this.reinitialize();
	}

	public async reinitialize() {
		const settings = await this.getSettings();
		await this.initializeFromSettings(settings);
	}

	public async getSettings(): Promise<Settings> {
		const usingWebWorker = this.harper instanceof WorkerLinter;

		const userDictionary = await this.harper.exportWords();
		userDictionary.sort();

		return {
			ignoredLints: await this.harper.exportIgnoredLints(),
			useWebWorker: usingWebWorker,
			lintSettings: await this.harper.getLintConfig(),
			userDictionary,
			dialect: await this.harper.getDialect(),
			delay: this.delay,
			ignoredGlobs: this.ignoredGlobs,
			lintEnabled: this.lintEnabled,
			regexMask: this.regexMask,
			useWebStyleLints: this.useWebStyleLints,
		};
	}

	/**
	 * Reset all lint rule overrides back to their defaults (null).
	 * Persists and reinitializes state to apply changes.
	 */
	public async resetAllRulesToDefaults(): Promise<void> {
		const settings = await this.getSettings();
		for (const key of Object.keys(settings.lintSettings)) {
			settings.lintSettings[key] = null;
		}
		await this.initializeFromSettings(settings);
	}

	/**
	 * Enable or disable all lint rules in bulk by setting explicit values.
	 * This overrides individual rule settings until changed again.
	 */
	public async setAllRulesEnabled(enabled: boolean): Promise<void> {
		const settings = await this.getSettings();
		for (const key of Object.keys(settings.lintSettings)) {
			settings.lintSettings[key] = enabled;
		}
		await this.initializeFromSettings(settings);
	}

	public async getDescriptionHTML(): Promise<Record<string, string>> {
		return await this.harper.getLintDescriptionsHTML();
	}

	/** Expose the structured lint configuration for UI rendering only.
	 * Rule state must still be persisted through flat `lintSettings`. */
	public async getStructuredLintConfig(): Promise<StructuredLintConfig> {
		return await this.harper.getStructuredLintConfig();
	}

	/** Expose the default lint configuration for UI rendering. */
	public async getDefaultLintConfig(): Promise<LintConfig> {
		return await this.harper.getDefaultLintConfig();
	}

	/** Effective config: merges defaults with overrides (null/undefined uses default). */
	public async getEffectiveLintConfig(): Promise<Record<string, boolean>> {
		return effectiveLintConfig(
			await this.getDefaultLintConfig(),
			(await this.getSettings()).lintSettings,
		);
	}

	/** Determine if any rules are enabled, considering defaults. */
	public async areAnyRulesEnabled(): Promise<boolean> {
		return Object.values(await this.getEffectiveLintConfig()).some(Boolean);
	}

	/** Get a reference to the CM editor extensions.
	 * Do not mutate the returned value, except via methods on this class. */
	public getCMEditorExtensions(): Extension[] {
		return this.editorExtensions;
	}

	/** Enables the editor linter by adding an extension to the editor extensions array. */
	public async enableEditorLinter(reinit = true) {
		if (!this.hasEditorLinter()) {
			this.editorExtensions.push(this.constructEditorLinter());
			this.lintEnabled = true;
			this.onExtensionChange();
			if (reinit) await this.reinitialize();
		}
	}

	/** Disables the editor linter by removing the extension from the editor extensions array. */
	public async disableEditorLinter(reinit = true) {
		while (this.hasEditorLinter()) {
			this.editorExtensions.pop();
		}
		this.lintEnabled = false;
		this.onExtensionChange();
		if (reinit) await this.reinitialize();
	}

	public hasEditorLinter(): boolean {
		return this.editorExtensions.length !== 0;
	}

	public toggleAutoLint() {
		if (this.hasEditorLinter()) {
			return this.disableEditorLinter();
		} else {
			return this.enableEditorLinter();
		}
	}

	/** Get a reference to the current linter.
	 * It's best not to hold on to this type and to instead use this function again if another reference is needed. */
	public getLinter(): Linter {
		return this.harper;
	}
}

async function configureLinter(harper: Linter, settings: Settings) {
	if (settings.ignoredLints !== undefined) {
		await harper.importIgnoredLints(settings.ignoredLints);
	}

	if (settings.userDictionary != null) {
		await harper.clearWords();
		if (settings.userDictionary.length > 0) {
			await harper.importWords(settings.userDictionary);
		}
	}

	await harper.setLintConfig(settings.lintSettings);
	await harper.setup();
}

function suggestionToLabel(sug: Suggestion): string {
	switch (sug.kind()) {
		case SuggestionKind.Remove:
			return 'Remove';
		case SuggestionKind.Replace:
			return `Replace with “${sug.get_replacement_text()}”`;
		case SuggestionKind.InsertAfter:
			return `Insert “${sug.get_replacement_text()}” after this.`;
	}
}
