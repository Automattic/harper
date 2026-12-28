import type { LintConfig } from 'harper.js';

export type RuleOverride = 'default' | 'on' | 'off';

export function effectiveChoice(
	names: readonly string[],
	config: LintConfig,
	defaults: LintConfig,
) {
	return names.find((name) => config[name] ?? defaults[name]);
}

/** Show Default when the effective choice matches the catalog without conflicting flags. */
export function choiceValue(names: readonly string[], config: LintConfig, defaults: LintConfig) {
	if (
		names.every((name) => (config[name] ?? defaults[name] ?? false) === (defaults[name] ?? false))
	) {
		return 'default';
	}
	return effectiveChoice(names, config, defaults) ?? 'off';
}

export function setChoice(
	config: LintConfig,
	names: readonly string[],
	value: string,
	defaults: LintConfig,
) {
	for (const name of names) {
		config[name] = value === 'default' ? (defaults[name] ?? false) : value === name;
	}
}

/** Group enablement keeps the current choice or selects an option if all are off. */
export function setChoiceOverride(
	config: LintConfig,
	names: readonly string[],
	value: RuleOverride,
	defaults: LintConfig,
) {
	const selection =
		value === 'on'
			? (effectiveChoice(names, config, defaults) ??
				names.find((name) => defaults[name]) ??
				names[0] ??
				'off')
			: value;
	setChoice(config, names, selection, defaults);
}
