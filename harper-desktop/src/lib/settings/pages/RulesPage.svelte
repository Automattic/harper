<script lang="ts">
import { Button, CloseIcon, IconButton, SearchField, SearchIcon, Select } from 'components';
import type { LintConfig, StructuredLintConfig, StructuredLintSetting } from 'harper.js';
import { onMount } from 'svelte';
import { Client } from '$lib/client';
import {
	choiceValue,
	effectiveChoice,
	type RuleOverride,
	setChoice,
	setChoiceOverride,
} from './ruleChoices';

type RuleItem = {
	id: string;
	name: string;
	desc: string;
	choices?: { value: string; label: string }[];
};
type RuleGroup = { id: string; title: string; desc: string; rules: RuleItem[] };
type MatchedRuleGroup = RuleGroup & { matchedRules: RuleItem[] };

const defaultRuleOptions: { value: RuleOverride; label: string }[] = [
	{ value: 'default', label: 'Default' },
	{ value: 'on', label: 'Enabled' },
	{ value: 'off', label: 'Disabled' },
];

let lintConfig: LintConfig = {};
let defaultLintConfig: LintConfig = {};
let structuredLintConfig: StructuredLintConfig | null = null;
let rulesSearch = '';
let expandedGroups: Record<string, boolean> = {};
let isLintConfigLoading = true;
let isLintConfigSaving = false;
let lintConfigError = '';

$: rulesQuery = rulesSearch.trim().toLowerCase();
$: ruleGroups = structuredLintConfig ? ruleGroupsFromStructuredConfig(structuredLintConfig) : [];
$: displayedRules = ruleGroups.flatMap((group) => group.rules);
$: enabledRuleCount = displayedRules.filter((rule) =>
	isRuleEnabled(rule, lintConfig, defaultLintConfig),
).length;
$: customizedRuleCount = displayedRules.filter(
	(rule) => ruleValue(rule, lintConfig, defaultLintConfig) !== 'default',
).length;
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
	isLintConfigLoading = false;
}

function ruleValue(rule: RuleItem, config: LintConfig, defaults: LintConfig): string {
	if (rule.choices) return choiceValue(ruleIds(rule), config, defaults);
	const value = config[rule.id];
	if (value == null || value === defaults[rule.id]) return 'default';
	return value ? 'on' : 'off';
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
		return [
			{
				id: setting.Bool.name,
				name: setting.Bool.label ?? ruleLabelFromKey(setting.Bool.name),
				desc: 'Harper rule from the curated rule catalog.',
			},
		];
	}

	if ('OneOfMany' in setting) {
		const { names, labels } = setting.OneOfMany;
		if (names.length === 0) return [];
		return [
			{
				id: names[0],
				name: ruleLabelFromKey(names[0]),
				desc: 'Choose one option or turn this rule off.',
				choices: names.map((name, index) => ({
					value: name,
					label: labels?.[index] ?? ruleLabelFromKey(name),
				})),
			},
		];
	}
	return [];
}

function ruleIds(rule: RuleItem): string[] {
	return rule.choices?.map(({ value }) => value) ?? [rule.id];
}

async function saveLintConfig(nextLintConfig: LintConfig) {
	const previousLintConfig = lintConfig;

	lintConfig = nextLintConfig;
	isLintConfigSaving = true;
	lintConfigError = '';

	try {
		await Client.setLintConfig(nextLintConfig);
	} catch (error) {
		lintConfig = previousLintConfig;
		lintConfigError = `Unable to save lint config: ${error}`;
	} finally {
		isLintConfigSaving = false;
	}
}

function setRuleOverride(config: LintConfig, rule: RuleItem, value: RuleOverride) {
	if (rule.choices) setChoiceOverride(config, ruleIds(rule), value, defaultLintConfig);
	else
		config[rule.id] = value === 'default' ? (defaultLintConfig[rule.id] ?? false) : value === 'on';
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
					rule.name.toLowerCase().includes(query) ||
					rule.desc.toLowerCase().includes(query) ||
					rule.choices?.some(({ label }) => label.toLowerCase().includes(query)),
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

function isRuleEnabled(rule: RuleItem, config: LintConfig, defaults: LintConfig) {
	return effectiveChoice(ruleIds(rule), config, defaults) !== undefined;
}

function allKnownRuleIds() {
	return new Set([
		...Object.keys(defaultLintConfig),
		...Object.keys(lintConfig),
		...displayedRules.flatMap(ruleIds),
	]);
}

async function selectRuleValue(rule: RuleItem, value: string) {
	const nextLintConfig = { ...lintConfig };
	if (rule.choices) setChoice(nextLintConfig, ruleIds(rule), value, defaultLintConfig);
	else setRuleOverride(nextLintConfig, rule, value as RuleOverride);
	await saveLintConfig(nextLintConfig);
}

async function setGroupOverride(group: RuleGroup, value: RuleOverride) {
	const nextLintConfig = { ...lintConfig };

	for (const rule of group.rules) {
		setRuleOverride(nextLintConfig, rule, value);
	}

	await saveLintConfig(nextLintConfig);
}

function getGroupState(
	group: RuleGroup,
	config: LintConfig,
	defaults: LintConfig,
): RuleOverride | 'mixed' {
	const values = group.rules.map((rule) => {
		const value = ruleValue(rule, config, defaults);
		return value === 'default' || value === 'off' ? value : 'on';
	});
	const first = values[0];
	return values.every((value) => value === first) ? first : 'mixed';
}

async function resetRules() {
	const nextLintConfig = { ...lintConfig };

	for (const rule of displayedRules) {
		setRuleOverride(nextLintConfig, rule, 'default');
	}

	await saveLintConfig(nextLintConfig);
}

async function disableRules() {
	const nextLintConfig = { ...lintConfig };

	for (const ruleId of allKnownRuleIds()) {
		nextLintConfig[ruleId] = false;
	}

	await saveLintConfig(nextLintConfig);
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
            {@const groupState = getGroupState(group, lintConfig, defaultLintConfig)}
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
                    {@const override = ruleValue(rule, lintConfig, defaultLintConfig)}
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
                        value={override}
                        items={rule.choices ? [{ value: "default", label: "Default" }, { value: "off", label: "Off" }, ...rule.choices] : defaultRuleOptions}
                        on:change={(event) => {
                          const value = (event.detail.currentTarget as HTMLSelectElement).value;
                          void selectRuleValue(rule, value);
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
