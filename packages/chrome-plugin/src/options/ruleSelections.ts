import type { LintConfig, StructuredLintSetting } from 'harper.js';

// One logical rule is either a single key or a list of mutually exclusive variants.
export function collectRuleSelections(settings: StructuredLintSetting[]): string[][] {
	return settings.flatMap((setting) => {
		if ('Bool' in setting) return [[setting.Bool.name]];
		if ('OneOfMany' in setting) return [setting.OneOfMany.names];
		return collectRuleSelections(setting.Group.child.settings);
	});
}

export function setRuleSelections(
	config: LintConfig,
	selections: string[][],
	value: boolean | null,
): void {
	for (const names of selections) {
		for (const [index, name] of names.entries()) {
			config[name] = value === true ? index === 0 : value;
		}
	}
}

export function getRuleSelectionsState(
	config: LintConfig,
	selections: string[][],
): 'default' | 'enable' | 'disable' | 'mixed' {
	if (selections.every((names) => names.every((name) => (config[name] ?? null) === null))) {
		return 'default';
	}
	if (selections.every((names) => names.some((name) => config[name] === true))) {
		return 'enable';
	}
	if (selections.every((names) => names.every((name) => config[name] === false))) {
		return 'disable';
	}
	return 'mixed';
}
