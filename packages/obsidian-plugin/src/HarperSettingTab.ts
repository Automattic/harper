import './index.js';
import type { LintConfig, StructuredLintConfig, StructuredLintSetting } from 'harper.js';
import { Dialect } from 'harper.js';
import { startCase } from 'lodash-es';
import type { ButtonComponent } from 'obsidian';
import { type App, Notice, PluginSettingTab, Setting, sanitizeHTMLToDom } from 'obsidian';
import { ConfirmModal } from './ConfirmModal';
import type HarperPlugin from './index.js';
import type State from './State.js';
import { effectiveLintConfig, type Settings } from './State.js';
import { linesToString, stringToLines } from './textUtils';

/** Obsidian 1.13 introduced update() for declarative tabs. Older hosts call display(). */
function refreshTab(tab: { update?(): void; display(): void }) {
	if (tab.update) tab.update();
	else tab.display();
}

export class HarperSettingTab extends PluginSettingTab {
	private settings?: Settings;
	private pending = Promise.resolve();
	private descriptionsHTML: Record<string, string> = {};
	private defaultLintConfig: LintConfig = {};
	private structuredLintConfig?: StructuredLintConfig;
	private currentRuleSearchQuery = '';
	private plugin: HarperPlugin;
	private toggleAllButton?: ButtonComponent;
	private ruleList?: HTMLElement;
	private expandedGroups = new Set<string>();

	private get state(): State | null {
		return this.plugin.state;
	}

	constructor(app: App, plugin: HarperPlugin) {
		super(app, plugin);
		this.plugin = plugin;
	}

	/** Refresh one consistent snapshot before building any controls. */
	async reload() {
		const state = this.state;
		if (!state) return;
		[this.settings, this.descriptionsHTML, this.defaultLintConfig, this.structuredLintConfig] =
			await Promise.all([
				state.getSettings(),
				state.getDescriptionHTML(),
				state.getDefaultLintConfig(),
				state.getStructuredLintConfig(),
			]);
		refreshTab(this);
	}

	setSettings(settings: Settings) {
		if (this.settings) Object.assign(this.settings, settings);
		else this.settings = settings;
	}

	/** Serialize edits from synchronous controls so later input cannot be saved first. */
	private change<T>(apply: (value: T) => Promise<void>) {
		return (value: T) => {
			this.pending = this.pending
				.then(() => apply(value))
				.catch((error: unknown) => {
					console.error('Harper settings:', error);
					new Notice('Harper could not save settings.');
				});
		};
	}

	/** Both Obsidian settings search and the legacy display path use the same controls. */
	getSettingDefinitions() {
		const setting = (
			name: string,
			desc: string,
			build: (row: Setting, settings: Settings) => void,
		) => ({
			name,
			desc,
			render: (row: Setting) => {
				if (this.settings) build(row, this.settings);
				else row.setDesc('Loading Harper settings...');
			},
		});

		return [
			setting(
				'Use Web Worker',
				'Whether to run the Harper engine in a separate thread. Improves stability and speed at the cost of memory.',
				(row, settings) => {
					row.addToggle((toggle) =>
						toggle.setValue(settings.useWebWorker).onChange(
							this.change(async (value) => {
								settings.useWebWorker = value;
								await this.state?.initializeFromSettings(settings);
							}),
						),
					);
				},
			),
			setting('English Dialect', '', (row, settings) => {
				row.addDropdown((dropdown) => {
					dropdown
						.addOption(Dialect.American.toString(), 'American')
						.addOption(Dialect.Canadian.toString(), 'Canadian')
						.addOption(Dialect.British.toString(), 'British')
						.addOption(Dialect.Australian.toString(), 'Australian')
						.addOption(Dialect.Indian.toString(), 'Indian')
						.setValue((settings.dialect ?? Dialect.American).toString())
						.onChange(
							this.change(async (value) => {
								const dialect = Number.parseInt(value, 10);
								settings.dialect = dialect;
								await this.state?.initializeFromSettings(settings);
								this.plugin.updateStatusBar(dialect);
							}),
						);
				});
			}),
			setting('Activate Harper', 'Enable or disable Harper with this option.', (row, settings) => {
				row.addToggle((toggle) =>
					toggle.setValue(settings.lintEnabled ?? true).onChange(
						this.change(async (_value) => {
							await this.state?.toggleAutoLint();
							this.plugin.updateStatusBar();
						}),
					),
				);
			}),
			setting(
				'Use Web-Style Lints',
				'Use a straight underline with a background color instead of the default squiggly underline.',
				(row, settings) => {
					row.addToggle((toggle) =>
						toggle.setValue(settings.useWebStyleLints ?? false).onChange(
							this.change(async (value) => {
								settings.useWebStyleLints = value;
								await this.state?.initializeFromSettings(settings);
							}),
						),
					);
				},
			),
			setting(
				'Mask',
				"Hide certain text from Harper's pedantic gaze with a regular expression. Follows the standard Rust syntax.",
				(row, settings) => {
					row.addTextArea((ta) =>
						ta.setValue(settings.regexMask ?? '').onChange(
							this.change(async (value) => {
								settings.regexMask = value;
								await this.state?.initializeFromSettings(settings);
							}),
						),
					);
				},
			),
			setting(
				'Personal Dictionary',
				'Make edits to your personal dictionary. Add names, places, or terms you use often. Each line should contain its own word.',
				(row, settings) => {
					row.addTextArea((ta) => {
						ta.inputEl.cols = 20;
						ta.inputEl.rows = 10;
						ta.setValue(linesToString(settings.userDictionary ?? [''])).onChange(
							this.change(async (v) => {
								const dict = stringToLines(v);
								settings.userDictionary = dict;
								await this.state?.initializeFromSettings(settings);
							}),
						);
					});
				},
			),
			setting(
				'Ignored Files',
				'Instruct Harper to ignore certain files in your vault. Accepts glob matches (`folder/**`, etc.). When ignoring a single file, do not forget to include the file extension (`journal_entry.md`, etc.).',
				(row, settings) => {
					row.addTextArea((ta) => {
						ta.inputEl.cols = 20;
						ta.setValue(linesToString(settings.ignoredGlobs ?? [''])).onChange(
							this.change(async (v) => {
								const lines = stringToLines(v);
								settings.ignoredGlobs = lines;
								await this.state?.initializeFromSettings(settings);
							}),
						);
					});
				},
			),
			setting(
				'Delay',
				'Set the delay (in milliseconds) before Harper checks your work after you make a change. Set to -1 for no delay.',
				(row, settings) => {
					row.addSlider((slider) => {
						slider
							.setDynamicTooltip()
							.setLimits(-1, 10000, 50)
							.setValue(settings.delay ?? -1)
							.onChange(
								this.change(async (value) => {
									settings.delay = value;
									await this.state?.initializeFromSettings(settings);
								}),
							);
					});
				},
			),
			setting('The Danger Zone', '', (row, settings) => {
				row.addButton((button) => {
					button
						.setButtonText('Forget Ignored Suggestions')
						.onClick(
							this.change(async () => {
								settings.ignoredLints = undefined;
								await this.state?.initializeFromSettings(settings);
							}),
						)
						.setWarning();
				});
			}),
			setting('Rules', 'Search for a specific Harper rule.', (row) => {
				row.addSearch((search) => {
					search
						.setValue(this.currentRuleSearchQuery)
						.setPlaceholder('Search for a rule...')
						.onChange((query) => {
							this.currentRuleSearchQuery = query;
							this.rerenderLintSettings();
						});
				});
			}),
			setting(
				'Reset Rules to Defaults',
				'Restore all rule overrides back to their default values. This does not affect other settings.',
				(row) => {
					row.addButton((button) => {
						button
							.setButtonText('Reset All to Defaults')
							.onClick(
								this.change(async () => {
									const confirmed = await ConfirmModal.ask(
										this.app,
										'Reset all rule overrides to their defaults? This cannot be undone.',
										'Reset rules',
									);
									if (!confirmed) return;
									await this.state?.resetAllRulesToDefaults();
									this.rerenderLintSettings();
									this.updateToggleAllRulesButton();
									new Notice('Harper rules reset to defaults');
								}),
							)
							.setWarning();
					});
				},
			),
			setting(
				'Toggle All Rules',
				'Enable or disable all rules in bulk. Overrides individual rule settings until changed again.',
				(row) => {
					row.addButton((button) => {
						this.toggleAllButton = button;
						this.updateToggleAllRulesButton();
						button.setWarning().onClick(
							this.change(async () => {
								const anyEnabledNow = await this.state?.areAnyRulesEnabled();
								const action = anyEnabledNow ? 'Disable' : 'Enable';
								const confirmed = await ConfirmModal.ask(
									this.app,
									`${action} all rules? This will override individual settings.`,
									`${action} all`,
								);
								if (!confirmed) return;

								await this.state?.setAllRulesEnabled(!anyEnabledNow);
								this.rerenderLintSettings();
								this.updateToggleAllRulesButton();
								new Notice(`All Harper rules ${anyEnabledNow ? 'disabled' : 'enabled'}`);
							}),
						);
					});
					row.settingEl.addClass('harper-rules');
					this.ruleList = row.settingEl.createDiv({ cls: 'harper-rule-list' });
					this.rerenderLintSettings();
				},
			),
		];
	}

	display() {
		this.containerEl.empty();
		for (const { name, desc, render } of this.getSettingDefinitions()) {
			const row = new Setting(this.containerEl).setName(name).setDesc(desc);
			render(row);
		}
	}

	private rerenderLintSettings() {
		const el = this.ruleList;
		if (!el || !this.settings) return;
		const effective = effectiveLintConfig(this.defaultLintConfig, this.settings.lintSettings);
		this.renderLintSettings(this.currentRuleSearchQuery, el, effective);
	}

	private updateToggleAllRulesButton() {
		if (!this.toggleAllButton || !this.settings) return;
		const effective = effectiveLintConfig(this.defaultLintConfig, this.settings.lintSettings);
		this.toggleAllButton.setButtonText(
			Object.values(effective).some(Boolean) ? 'Disable All Rules' : 'Enable All Rules',
		);
	}

	private renderLintSettings(
		searchQuery: string,
		containerEl: HTMLElement,
		effectiveConfig: Record<string, boolean>,
	) {
		containerEl.empty();

		const queryLower = searchQuery.toLowerCase();

		if (!this.structuredLintConfig) {
			return;
		}

		const rendered = this.renderStructuredSettings(
			this.structuredLintConfig.settings,
			containerEl,
			effectiveConfig,
			queryLower,
			0,
			false,
		);

		if (rendered === 0) {
			containerEl.createEl('p', { text: 'No rules match your search.' });
		}
	}

	private renderStructuredSettings(
		settings: StructuredLintSetting[],
		containerEl: HTMLElement,
		effectiveConfig: Record<string, boolean>,
		queryLower: string,
		depth: number,
		forceShow: boolean,
		path: string[] = [],
	): number {
		let rendered = 0;

		for (const setting of settings) {
			if ('Group' in setting) {
				const groupPath = [...path, setting.Group.label];
				const groupKey = groupPath.join(' / ');
				const groupMatches =
					queryLower !== '' &&
					(setting.Group.label.toLowerCase().includes(queryLower) ||
						setting.Group.description.toLowerCase().includes(queryLower));

				const childEl = createDiv({ cls: 'harper-rule-group' });

				const childCount = this.renderStructuredSettings(
					setting.Group.child.settings,
					childEl,
					effectiveConfig,
					queryLower,
					depth + 1,
					forceShow || groupMatches,
					groupPath,
				);

				if (childCount === 0) {
					continue;
				}

				const groupRules = this.collectRuleNames(setting.Group.child.settings);
				const isExpanded = queryLower !== '' || this.expandedGroups.has(groupKey);

				this.renderGroupSetting(
					setting.Group.label,
					setting.Group.description,
					groupKey,
					groupRules,
					containerEl,
					childEl,
					isExpanded,
				);
				rendered += childCount;
				continue;
			}

			if ('Bool' in setting) {
				if (!this.shouldRenderRule(setting.Bool.name, setting.Bool.label, queryLower, forceShow)) {
					continue;
				}

				this.renderBoolSetting(setting.Bool.name, setting.Bool.label, containerEl, effectiveConfig);
				rendered += 1;
				continue;
			}

			if ('OneOfMany' in setting) {
				if (!this.shouldRenderOneOfMany(setting.OneOfMany, queryLower, forceShow)) {
					continue;
				}

				this.renderOneOfManySetting(setting.OneOfMany, containerEl, effectiveConfig);
				rendered += 1;
			}
		}

		return rendered;
	}

	private collectRuleNames(settings: StructuredLintSetting[]): string[] {
		const out: string[] = [];

		for (const setting of settings) {
			if ('Bool' in setting) {
				out.push(setting.Bool.name);
				continue;
			}

			if ('OneOfMany' in setting) {
				out.push(...setting.OneOfMany.names);
				continue;
			}

			out.push(...this.collectRuleNames(setting.Group.child.settings));
		}

		return out;
	}

	private renderGroupSetting(
		label: string,
		description: string,
		groupKey: string,
		ruleNames: string[],
		containerEl: HTMLElement,
		childEl: HTMLElement,
		isExpanded: boolean,
	) {
		const state = this.getGroupState(ruleNames);
		const defaultLabel = state === 'mixed' ? 'Default (mixed)' : 'Default';

		new Setting(containerEl)
			.setName(label)
			.setDesc(description)
			.addButton((button) => {
				this.setButtonHoverText(
					button,
					isExpanded ? `Collapse the ${label} category` : `Expand the ${label} category`,
				);

				button.setButtonText(isExpanded ? 'Collapse' : 'Expand').onClick(() => {
					if (this.expandedGroups.has(groupKey)) {
						this.expandedGroups.delete(groupKey);
					} else {
						this.expandedGroups.add(groupKey);
					}

					this.rerenderLintSettings();
				});
			})
			.addDropdown((dropdown) => {
				this.setDropdownHoverText(
					dropdown,
					`Set all rules in the ${label} category to their default, on, or off state.`,
				);

				dropdown
					.addOption('default', defaultLabel)
					.addOption('enable', 'On')
					.addOption('disable', 'Off')
					.setValue(state === 'mixed' ? 'default' : state)
					.onChange(
						this.change(async (value) => {
							const settings = this.settings;
							if (!settings) {
								return;
							}

							for (const ruleName of ruleNames) {
								settings.lintSettings[ruleName] = value === 'default' ? null : value === 'enable';
							}

							await this.state?.initializeFromSettings(settings);
							this.rerenderLintSettings();
							this.updateToggleAllRulesButton();
						}),
					);
			});

		if (isExpanded) {
			containerEl.appendChild(childEl);
		}
	}

	private setButtonHoverText(button: ButtonComponent, text: string) {
		button.setTooltip(text);
		button.buttonEl.setAttribute('title', text);
	}

	private setDropdownHoverText(dropdown: { selectEl?: HTMLSelectElement }, text: string) {
		dropdown.selectEl?.setAttribute('title', text);
	}

	private getGroupState(ruleNames: string[]): 'default' | 'enable' | 'disable' | 'mixed' {
		const settings = this.settings;
		if (!settings) {
			return 'default';
		}

		const values = ruleNames.map((ruleName) => settings.lintSettings[ruleName] ?? null);

		if (values.every((value) => value === null)) {
			return 'default';
		}

		if (values.every((value) => value === true)) {
			return 'enable';
		}

		if (values.every((value) => value === false)) {
			return 'disable';
		}

		return 'mixed';
	}

	private shouldRenderRule(
		ruleName: string,
		label: string | null | undefined,
		queryLower: string,
		forceShow: boolean,
	) {
		if (forceShow || queryLower === '') {
			return true;
		}

		const descriptionHTML = this.descriptionsHTML?.[ruleName] ?? '';
		return (
			ruleName.toLowerCase().includes(queryLower) ||
			(label?.toLowerCase().includes(queryLower) ?? false) ||
			descriptionHTML.toLowerCase().includes(queryLower)
		);
	}

	private shouldRenderOneOfMany(
		setting: Extract<StructuredLintSetting, { OneOfMany: unknown }>['OneOfMany'],
		queryLower: string,
		forceShow: boolean,
	) {
		if (forceShow || queryLower === '') {
			return true;
		}

		return setting.names.some((name, index) =>
			this.shouldRenderRule(name, setting.labels?.[index], queryLower, false),
		);
	}

	private renderBoolSetting(
		setting: string,
		label: string | null | undefined,
		containerEl: HTMLElement,
		effectiveConfig: Record<string, boolean>,
	) {
		if (!this.settings) {
			return;
		}

		const value = this.settings.lintSettings[setting];
		const descriptionHTML = this.descriptionsHTML?.[setting] ?? '';

		const defaultVal = this.defaultLintConfig?.[setting];

		new Setting(containerEl)
			.setName(label ?? startCase(setting))
			.setDesc(sanitizeHTMLToDom(descriptionHTML))
			.addDropdown((dropdown) => {
				this.setDropdownHoverText(
					dropdown,
					`Set ${label ?? startCase(setting)} to on or off. Labels marked default reflect the current default behavior.`,
				);

				const effective: boolean | undefined = effectiveConfig[setting];
				const usingDefault = value === null;
				const onLabel = usingDefault && defaultVal === true ? 'On (default)' : 'On';
				const offLabel = usingDefault && defaultVal === false ? 'Off (default)' : 'Off';
				dropdown
					.addOption('enable', onLabel)
					.addOption('disable', offLabel)
					.setValue(effective ? 'enable' : 'disable')
					.onChange(
						this.change(async (v) => {
							const settings = this.settings;
							if (!settings) return;

							// The structured config only organizes rules for display.
							// Persist changes through the flat lint config keyed by rule name.
							settings.lintSettings[setting] = v === 'enable';
							await this.state?.initializeFromSettings(settings);
							this.rerenderLintSettings();
							this.updateToggleAllRulesButton();
						}),
					);
			});
	}

	private renderOneOfManySetting(
		setting: Extract<StructuredLintSetting, { OneOfMany: unknown }>['OneOfMany'],
		containerEl: HTMLElement,
		effectiveConfig: Record<string, boolean>,
	) {
		if (!this.settings) {
			return;
		}

		const currentName =
			setting.names.find((name) => effectiveConfig[name]) ?? setting.name ?? setting.names[0];
		const label =
			setting.labels?.join(' / ') ?? setting.names.map((name) => startCase(name)).join(' / ');

		new Setting(containerEl).setName(label).addDropdown((dropdown) => {
			this.setDropdownHoverText(dropdown, `Choose an option for ${label}.`);

			for (const [index, name] of setting.names.entries()) {
				dropdown.addOption(name, setting.labels?.[index] ?? startCase(name));
			}

			dropdown.setValue(currentName).onChange(
				this.change(async (selected) => {
					const settings = this.settings;
					if (!settings) return;

					// The structured config only organizes rules for display.
					// Persist changes through the flat lint config keyed by rule name.
					for (const name of setting.names) {
						settings.lintSettings[name] = name === selected;
					}

					await this.state?.initializeFromSettings(settings);
					this.rerenderLintSettings();
					this.updateToggleAllRulesButton();
				}),
			);
		});
	}
}

// Note: dropdowns present only On/Off. When using defaults (unset),
// the matching option label includes "(default)".
