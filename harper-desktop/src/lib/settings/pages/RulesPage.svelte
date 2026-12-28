<script lang="ts">
import { Button, CloseIcon, IconButton, SearchField, SearchIcon, Select } from 'components';
import type { LintConfig, StructuredLintConfig, StructuredLintSetting } from 'harper.js';
import { onMount } from 'svelte';
import { Client } from '$lib/client';

type RuleOverride = 'default' | 'on' | 'off';
type RuleItem = { id: string; name: string; desc: string };
type RuleGroup = { id: string; title: string; desc: string; rules: RuleItem[] };
type MatchedRuleGroup = RuleGroup & { matchedRules: RuleItem[] };

const titleCaseRule = 'UseTitleCase';
const capitalizeNamesRule = 'UseTitleCaseCapitalizingNames';
type TitleCaseMode = 'off' | typeof titleCaseRule | typeof capitalizeNamesRule;

const titleCaseOptions: { value: TitleCaseMode; label: string }[] = [
	{ value: 'off', label: 'Off' },
	{ value: titleCaseRule, label: 'Preserve name casing' },
	{ value: capitalizeNamesRule, label: 'Capitalize names' },
];

const defaultRuleOptions: { value: RuleOverride; label: string }[] = [
	{ value: 'default', label: 'Default' },
	{ value: 'on', label: 'Enabled' },
	{ value: 'off', label: 'Disabled' },
];

let lintConfig: LintConfig | null = null;
let defaultLintConfig: LintConfig | null = null;
let structuredLintConfig: StructuredLintConfig | null = null;
let rules: Record<string, RuleOverride> = {};
let rulesSearch = '';
let expandedGroups: Record<string, boolean> = {};
let isLintConfigLoading = true;
let isLintConfigSaving = false;
let lintConfigError = '';

$: rulesQuery = rulesSearch.trim().toLowerCase();
$: ruleGroups = structuredLintConfig ? ruleGroupsFromStructuredConfig(structuredLintConfig) : [];
$: displayedRules = ruleGroups.flatMap((group) => group.rules);
$: titleCaseMode = getTitleCaseMode(lintConfig, defaultLintConfig);
$: enabledRuleCount = displayedRules.filter((rule) =>
	isRuleEnabled(rule, lintConfig, defaultLintConfig),
).length;
$: customizedRuleCount = Object.values(rules).filter((value) => value !== 'default').length;
$: filteredRuleGroups = getFilteredRuleGroups(ruleGroups, rulesQuery);

onMount(() => {
	void loadLintConfig();

	const refreshLintConfig = () => {
		if (!isLintConfigSaving) {
			void loadLintConfig();
		}
	};

	window.addEventListener('focus', refreshLintConfig);

	return () => {
		window.removeEventListener('focus', refreshLintConfig);
	};
});

async function loadLintConfig() {
	isLintConfigLoading = true;
	lintConfigError = '';

	const [fetchedLintConfig, fetchedDefaultLintConfig, fetchedStructuredLintConfig] =
		await Promise.all([
			Client.getLintConfig(),
			Client.getDefaultLintConfig(),
			Client.getStructuredLintConfig(),
		]);

	lintConfig = fetchedLintConfig;
	defaultLintConfig = fetchedDefaultLintConfig;
	structuredLintConfig = fetchedStructuredLintConfig;
	rules = rulesFromLintConfig(fetchedLintConfig, fetchedDefaultLintConfig);
	isLintConfigLoading = false;
}

function rulesFromLintConfig(
	config: LintConfig,
	defaultConfig: LintConfig,
): Record<string, RuleOverride> {
	const overrides = Object.fromEntries(
		Object.entries(config)
			.filter(([ruleId]) => ruleId !== capitalizeNamesRule)
			.map(([ruleId, value]) => [
				ruleId,
				value === defaultConfig[ruleId] ? 'default' : lintValueToRuleOverride(value),
			]),
	);
	overrides[titleCaseRule] = getTitleCaseOverride(config, defaultConfig);
	return overrides;
}

function getTitleCaseMode(
	config: LintConfig | null,
	defaults: LintConfig | null = null,
): TitleCaseMode {
	if (config?.[titleCaseRule] ?? defaults?.[titleCaseRule]) return titleCaseRule;
	if (config?.[capitalizeNamesRule] ?? defaults?.[capitalizeNamesRule]) return capitalizeNamesRule;
	return 'off';
}

function getTitleCaseOverride(config: LintConfig, defaults: LintConfig | null): RuleOverride {
	const mode = getTitleCaseMode(config, defaults);
	if (mode === getTitleCaseMode(defaults)) return 'default';
	return mode === 'off' ? 'off' : 'on';
}

function writeTitleCaseMode(config: LintConfig, mode: TitleCaseMode) {
	config[titleCaseRule] = mode === titleCaseRule;
	config[capitalizeNamesRule] = mode === capitalizeNamesRule;
}

function lintValueToRuleOverride(value: boolean | null | undefined): RuleOverride {
	if (value === true) return 'on';
	if (value === false) return 'off';
	return 'default';
}

function ruleOverrideToLintValue(ruleId: string, value: RuleOverride): boolean {
	if (value === 'on') return true;
	if (value === 'off') return false;

	return defaultLintConfig?.[ruleId] ?? false;
}

function ruleLabelFromKey(key: string) {
	return key
		.replace(/([a-z0-9])([A-Z])/g, '$1 $2')
		.replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
		.trim();
}

function ruleGroupsFromStructuredConfig(config: StructuredLintConfig): RuleGroup[] {
	const groups: RuleGroup[] = [];
	const looseRules: RuleItem[] = [];

	for (const setting of config.settings) {
		if ('Group' in setting) {
			groups.push(...groupsFromSetting(setting.Group));
		} else {
			looseRules.push(...rulesFromSetting(setting));
		}
	}

	if (looseRules.length > 0) {
		groups.push({
			id: 'ungrouped-rules',
			title: 'Ungrouped Rules',
			desc: "Rules from the app's current lint configuration that are not assigned to a category.",
			rules: looseRules,
		});
	}

	return groups;
}

function groupsFromSetting(
	group: Extract<StructuredLintSetting, { Group: unknown }>['Group'],
): RuleGroup[] {
	const groups: RuleGroup[] = [];
	const rules: RuleItem[] = [];

	for (const setting of group.child.settings) {
		if ('Group' in setting) {
			groups.push(...groupsFromSetting(setting.Group));
		} else {
			rules.push(...rulesFromSetting(setting));
		}
	}

	if (rules.length > 0) {
		groups.unshift({
			id: `${groups.length}-${group.label}`,
			title: group.label,
			desc: group.description,
			rules,
		});
	}

	return groups;
}

function rulesFromSetting(setting: StructuredLintSetting): RuleItem[] {
	if ('Bool' in setting) {
		return ruleFromKey(
			setting.Bool.name,
			setting.Bool.label,
			'Harper rule from the curated rule catalog.',
		);
	}

	if ('OneOfMany' in setting) {
		return setting.OneOfMany.names.flatMap((name, index) =>
			ruleFromKey(
				name,
				setting.OneOfMany.labels?.[index],
				'Harper rule option from the curated rule catalog.',
			),
		);
	}

	return [];
}

function ruleFromKey(id: string, label: string | null | undefined, desc: string): RuleItem[] {
	if (id === capitalizeNamesRule) return [];
	if (id === titleCaseRule) {
		return [
			{
				id,
				name: 'Use Title Case',
				desc: 'Use title case in headings. Choose whether to capitalize lowercase names at the start of a heading.',
			},
		];
	}
	return [{ id, name: label ?? ruleLabelFromKey(id), desc }];
}

async function saveLintConfig(nextLintConfig: LintConfig, nextRules: Record<string, RuleOverride>) {
	const previousLintConfig = lintConfig;
	const previousRules = rules;

	lintConfig = nextLintConfig;
	rules = nextRules;
	isLintConfigSaving = true;
	lintConfigError = '';

	try {
		await Client.setLintConfig(nextLintConfig);
	} catch (error) {
		lintConfig = previousLintConfig;
		rules = previousRules;
		lintConfigError = `Unable to save lint config: ${error}`;
	} finally {
		isLintConfigSaving = false;
	}
}

function setLintConfigRuleValue(
	config: LintConfig,
	ruleId: string,
	value: RuleOverride,
): RuleOverride {
	if (ruleId === titleCaseRule) {
		let mode = getTitleCaseMode(defaultLintConfig);
		if (value === 'off') mode = 'off';
		if (value === 'on') {
			const currentMode = getTitleCaseMode(config, defaultLintConfig);
			mode = [currentMode, mode].find((choice) => choice !== 'off') ?? titleCaseRule;
		}
		writeTitleCaseMode(config, mode);
		return getTitleCaseOverride(config, defaultLintConfig);
	}

	config[ruleId] = ruleOverrideToLintValue(ruleId, value);
	return value;
}

function getFilteredRuleGroups(ruleGroups: RuleGroup[], query: string): MatchedRuleGroup[] {
	if (!query) {
		return ruleGroups.map((group) => ({ ...group, matchedRules: group.rules }));
	}

	return ruleGroups
		.map((group) => {
			const groupMatches =
				group.title.toLowerCase().includes(query) || group.desc.toLowerCase().includes(query);
			const matchedRules = group.rules.filter(
				(rule) =>
					rule.name.toLowerCase().includes(query) || rule.desc.toLowerCase().includes(query),
			);

			if (groupMatches) {
				return { ...group, matchedRules: group.rules };
			}

			if (matchedRules.length > 0) {
				return { ...group, matchedRules };
			}

			return null;
		})
		.filter((group): group is MatchedRuleGroup => group !== null);
}

function isRuleEnabled(rule: RuleItem, config: LintConfig | null, defaults: LintConfig | null) {
	return rule.id === titleCaseRule
		? getTitleCaseMode(config, defaults) !== 'off'
		: (config?.[rule.id] ?? defaults?.[rule.id] ?? false);
}

function allKnownRuleIds() {
	return new Set([
		...Object.keys(defaultLintConfig ?? {}),
		...Object.keys(lintConfig ?? {}),
		...displayedRules.flatMap(({ id }) =>
			id === titleCaseRule ? [id, capitalizeNamesRule] : [id],
		),
	]);
}

async function setTitleCaseMode(mode: TitleCaseMode) {
	if (!lintConfig) return;

	const nextLintConfig = { ...lintConfig };
	writeTitleCaseMode(nextLintConfig, mode);
	await saveLintConfig(nextLintConfig, {
		...rules,
		[titleCaseRule]: getTitleCaseOverride(nextLintConfig, defaultLintConfig),
	});
}

async function setRuleOverride(ruleId: string, value: RuleOverride) {
	const nextRules = { ...rules };

	nextRules[ruleId] = value;

	if (!lintConfig) {
		rules = nextRules;
		return;
	}

	const nextLintConfig = { ...lintConfig };
	setLintConfigRuleValue(nextLintConfig, ruleId, value);
	await saveLintConfig(nextLintConfig, nextRules);
}

async function setGroupOverride(group: RuleGroup, value: RuleOverride) {
	const nextRules = { ...rules };
	const nextLintConfig = lintConfig ? { ...lintConfig } : null;

	for (const rule of group.rules) {
		nextRules[rule.id] = nextLintConfig
			? setLintConfigRuleValue(nextLintConfig, rule.id, value)
			: value;
	}

	if (!nextLintConfig) {
		rules = nextRules;
		return;
	}

	await saveLintConfig(nextLintConfig, nextRules);
}

function getGroupState(
	group: RuleGroup,
	overrides: Record<string, RuleOverride>,
): RuleOverride | 'mixed' {
	const values = group.rules.map((rule) => overrides[rule.id] ?? 'default');
	const first = values[0];
	return values.every((value) => value === first) ? first : 'mixed';
}

async function resetRules() {
	if (!lintConfig) {
		rules = {};
		return;
	}

	const nextLintConfig = { ...lintConfig };

	for (const rule of displayedRules) {
		setLintConfigRuleValue(nextLintConfig, rule.id, 'default');
	}

	await saveLintConfig(
		nextLintConfig,
		rulesFromLintConfig(nextLintConfig, defaultLintConfig ?? {}),
	);
}

async function disableRules() {
	const nextLintConfig = { ...(lintConfig ?? defaultLintConfig ?? {}) };

	for (const ruleId of allKnownRuleIds()) {
		nextLintConfig[ruleId] = false;
	}

	const nextRules = rulesFromLintConfig(nextLintConfig, defaultLintConfig ?? {});

	if (!lintConfig) {
		rules = nextRules;
		return;
	}

	await saveLintConfig(nextLintConfig, nextRules);
}

function toggleGroup(groupId: string) {
	if (rulesQuery) return;
	expandedGroups = { ...expandedGroups, [groupId]: !expandedGroups[groupId] };
}
</script>

<section>
        <div class="rules-heading">
          <div class="eyebrow">Rules</div>
          <h1>{displayedRules.length} Rules Available</h1>
          <p>{enabledRuleCount} enabled, {customizedRuleCount} customized.</p>
        </div>

        {#if isLintConfigLoading}
          <p class="result-summary">Loading lint config...</p>
        {:else if lintConfigError}
          <p class="result-summary">{lintConfigError}</p>
        {:else if isLintConfigSaving}
          <p class="result-summary">Saving lint config...</p>
        {/if}

        <div class="sticky-tools">
          <SearchField class="rule-search" placeholder="Search rules..." bind:value={rulesSearch}>
            <SearchIcon slot="leading" className="control-icon" />
            {#if rulesSearch}
              <IconButton slot="trailing" aria-label="Clear search" on:click={() => (rulesSearch = "")}>
                <CloseIcon className="control-icon" />
              </IconButton>
            {/if}
          </SearchField>
          <Button unstyled class="button" type="button" disabled={isLintConfigLoading || isLintConfigSaving} on:click={resetRules}>
            Reset to defaults
          </Button>
          <Button unstyled class="button" type="button" disabled={isLintConfigLoading || isLintConfigSaving} on:click={disableRules}>
            Disable all
          </Button>
        </div>

        {#if rulesQuery}
          <p class="result-summary">
            {filteredRuleGroups.reduce((total, group) => total + group.matchedRules.length, 0)}
            rules match "{rulesSearch}" across {filteredRuleGroups.length} groups.
          </p>
        {/if}

        <div class="rule-groups">
          {#each filteredRuleGroups as group}
            {@const expanded = rulesQuery || expandedGroups[group.id]}
            {@const groupState = getGroupState(group, rules)}
            <article class="rule-group">
              <Button unstyled class="group-head" type="button" on:click={() => toggleGroup(group.id)}>
                <svg class:expanded class="chevron" viewBox="0 0 16 16" aria-hidden="true">
                  <path
                    fill-rule="evenodd"
                    d="M6.22 4.22a.75.75 0 0 1 1.06 0l3.25 3.25a.75.75 0 0 1 0 1.06l-3.25 3.25a.75.75 0 0 1-1.06-1.06L8.94 8 6.22 5.28a.75.75 0 0 1 0-1.06Z"
                    clip-rule="evenodd"
                  />
                </svg>
                <span class="grow">
                  <strong>{group.title}</strong>
                  <p>{group.desc}</p>
                  <small>
                    {group.rules.length} rules, {group.rules.filter((rule) => isRuleEnabled(rule, lintConfig, defaultLintConfig)).length}
                    enabled
                  </small>
                </span>
                <Select
                  unstyled
                  class="select compact"
                  disabled={isLintConfigLoading || isLintConfigSaving}
                  value={groupState === "mixed" ? "default" : groupState}
                  on:click={(event) => event.detail.stopPropagation()}
                  on:change={(event) => setGroupOverride(group, (event.detail.currentTarget as HTMLSelectElement).value as RuleOverride)}
                >
                  <option value="default">{groupState === "mixed" ? "Mixed" : "Default"}</option>
                  <option value="on">Enable all</option>
                  <option value="off">Disable all</option>
                </Select>
              </Button>

              {#if expanded}
                <div class="rules-list">
                  {#each group.matchedRules as rule}
                    {@const override = rules[rule.id] ?? "default"}
                    <div class:customized={override !== "default"} class="rule-row">
                      <div class="grow">
                        <strong>{rule.name}</strong>
                        {#if override !== "default"}
                          <span class="pill amber">Customized</span>
                        {/if}
                        <p>{rule.desc}</p>
                      </div>
                      <Select
                        unstyled
                        class="select compact"
                        aria-label={rule.name}
                        disabled={isLintConfigLoading || isLintConfigSaving}
                        value={rule.id === titleCaseRule ? titleCaseMode : override}
                        items={rule.id === titleCaseRule ? titleCaseOptions : defaultRuleOptions}
                        on:change={(event) => {
                          const value = (event.detail.currentTarget as HTMLSelectElement).value;
                          if (rule.id === titleCaseRule) void setTitleCaseMode(value as TitleCaseMode);
                          else void setRuleOverride(rule.id, value as RuleOverride);
                        }}
                      />
                    </div>
                  {/each}
                </div>
              {/if}
            </article>
          {/each}
        </div>
      </section>
