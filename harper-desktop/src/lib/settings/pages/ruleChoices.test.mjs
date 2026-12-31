import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { choiceValue, setChoice, setChoiceOverride } from './ruleChoices.ts';

function* choices(settings) {
	for (const setting of settings) {
		if (setting.OneOfMany) yield setting.OneOfMany;
		if (setting.Group) yield* choices(setting.Group.child.settings);
	}
}

const catalog = JSON.parse(
	readFileSync(new URL('../../../../../harper-core/default_config.json', import.meta.url), 'utf8'),
);
const catalogChoices = [...choices(catalog.settings)];

for (const choice of [
	catalogChoices.find(({ name }) => name === 'UseTitleCase'),
	catalogChoices.find(({ name }) => name === 'OrthographicConsistency'),
]) {
	test(`${choice.name} uses the same Default, Off, alternative, and group controls`, () => {
		const { names, name: defaultName } = choice;
		const alternative = names.find((name) => name !== defaultName);
		const defaults = Object.fromEntries(names.map((name) => [name, name === defaultName]));
		const config = { [defaultName]: false, UnrelatedRule: true };
		assert.equal(choiceValue(names, config, defaults), 'off');

		setChoice(config, names, alternative, defaults);
		assert.equal(choiceValue(names, config, defaults), alternative);
		assert.equal(names.filter((name) => config[name]).length, 1);

		setChoiceOverride(config, names, 'on', defaults);
		assert.equal(choiceValue(names, config, defaults), alternative);
		setChoiceOverride(config, names, 'off', defaults);
		assert.ok(names.every((name) => config[name] === false));

		setChoiceOverride(config, names, 'on', defaults);
		assert.deepEqual(
			names.filter((name) => config[name]),
			[defaultName],
		);
		setChoiceOverride(config, names, 'default', defaults);
		assert.equal(choiceValue(names, config, defaults), 'default');
		assert.equal(config.UnrelatedRule, true);
	});
}
