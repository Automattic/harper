// Run with `pnpm test`, after building `harper.js` (`just build-harperjs`).

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { LocalLinter } from 'harper.js';
import { binary } from 'harper.js/binary';
import { chunkSource, mergeAnswers, readAnswer } from '../src/generate/extract.ts';
import { gateRules } from '../src/generate/gate.ts';
import { generateWeirpack } from '../src/generate/generate.ts';
import { buildHabitRules } from '../src/generate/habits.ts';
import { sentenceAround } from '../src/generate/prepass.ts';
import { buildDictionary, buildRule } from '../src/generate/rules.ts';
import type { InferenceProvider, LinterFactory, Preference } from '../src/generate/types.ts';

const createLinter: LinterFactory = (dialect) => new LocalLinter({ binary, dialect });

const manifest = { author: 'Test', version: '0.1.0', description: 'A test.', license: 'MIT' };

const story = `Kaladin walked toward the Shattered Plains. The Stormfather watched from above.

Kaladin's spear was heavy, and the bridgemen ran beside him.`;

function prefer(prefer: string, ...insteadOf: string[]): Preference {
	return { prefer, insteadOf, kind: 'spelling' };
}

test('a sentence is found across the line breaks of wrapped text', () => {
	const source = 'One. The Stormfather\nwatched from above. Three.';
	const start = source.indexOf('Stormfather');

	assert.equal(
		sentenceAround(source, start, start + 'Stormfather'.length),
		'The Stormfather watched from above.',
	);
});

test('the source is split between paragraphs', () => {
	assert.deepEqual(chunkSource('aaaa\n\nbbbb\n\ncccc', 10), ['aaaa\n\nbbbb', 'cccc']);
	assert.deepEqual(chunkSource('aaaaaaaaaaaa', 5), ['aaaaa', 'aaaaa', 'aa']);
});

test('an answer that ignores the schema loses only what it got wrong', () => {
	const answer = readAnswer(
		{
			words: [
				{ word: 'Kaladin', verdict: 'term', partOfSpeech: 'properNoun' },
				{ word: 'Kaladin', verdict: 'maybe', partOfSpeech: 'properNoun' },
				{ word: 'Dalinar', verdict: 'term', partOfSpeech: 'properNoun' },
				{ word: 'bridgemen', verdict: 'term', partOfSpeech: 'a thing' },
				'nonsense',
			],
			preferences: [
				{ prefer: 'Stormfather', insteadOf: ['Storm Father', 7], kind: 'spelling' },
				{ prefer: 'toward', insteadOf: [], kind: 'wordChoice' },
				{ insteadOf: ['x'] },
			],
		},
		new Set(['Kaladin', 'bridgemen']),
	);

	assert.deepEqual(answer.words, [
		{ word: 'Kaladin', verdict: 'term', partOfSpeech: 'properNoun' },
		{ word: 'bridgemen', verdict: 'term', partOfSpeech: 'other' },
	]);
	assert.deepEqual(answer.preferences, [prefer('Stormfather', 'Storm Father')]);
	assert.deepEqual(readAnswer('not even an object', new Set()), { words: [], preferences: [] });
});

test('answers for several chunks are combined', () => {
	const findings = mergeAnswers([
		{
			words: [{ word: 'Kaladn', verdict: 'typo', partOfSpeech: 'properNoun' }],
			preferences: [prefer('Stormfather', 'Storm Father')],
		},
		{ words: [], preferences: [prefer('Stormfather', 'Storm-father', 'Storm Father')] },
	]);

	assert.deepEqual(findings.typos, ['Kaladn']);
	assert.deepEqual(findings.preferences, [prefer('Stormfather', 'Storm Father', 'Storm-father')]);
});

test('a rule is tested with the sentence the author wrote', () => {
	const rule = buildRule(prefer('Stormfather', 'Storm Father', 'storm-father'), story, new Set());

	assert.ok('source' in rule);
	assert.equal(rule.name, 'UseStormfather');
	assert.equal(
		rule.source,
		`expr main [(Storm Father), (storm-father)]

let message "Write this as \`Stormfather\`."
let description "Corrects \`Storm Father\`, \`storm-father\` to \`Stormfather\`, the form this pack's author uses."
let kind "Spelling"
let becomes "Stormfather"
let strategy "Exact"

test "The Storm Father watched from above." "The Stormfather watched from above."
test "The storm-father watched from above." "The Stormfather watched from above."
allows "The Stormfather watched from above."
`,
	);
});

test('a lowercase form keeps the case of what it replaces', () => {
	const rule = buildRule(prefer('toward', 'Towards'), story, new Set());

	assert.ok('source' in rule);
	assert.match(rule.source, /expr main \(towards\)/);
	assert.match(rule.source, /let strategy "MatchCase"/);
});

test('a form with capitals can correct other capitals of the same words', async () => {
	const rule = buildRule(
		{
			prefer: 'Shattered Plains',
			insteadOf: ['shattered plains', 'Shattered plains'],
			kind: 'capitalization',
		},
		story,
		new Set(),
	);

	assert.ok('source' in rule);
	// The two forms are the same words, so they are one expression.
	assert.match(rule.source, /expr main \(shattered plains\)\n/);
	assert.match(rule.source, /let strategy "Exact"/);
	assert.match(rule.source, /let kind "Capitalization"/);
	assert.match(
		rule.source,
		/test "Kaladin walked toward the Shattered plains\." "Kaladin walked toward the Shattered Plains\."/,
	);

	// Its own tests pass, and it leaves the author's capitals alone.
	const { passed, rejected } = await gateRules([rule], story, createLinter);
	assert.deepEqual(rejected, []);
	assert.equal(passed.length, 1);
});

test('rule names do not collide', () => {
	const taken = new Set<string>();
	const first = buildRule(prefer('Shattered Plains', 'Shatterplains'), story, taken);
	const second = buildRule(prefer('Shattered Plains', 'Shattered Plain'), story, taken);

	assert.equal(first.name, 'UseShatteredPlains');
	assert.equal(second.name, 'UseShatteredPlains2');
});

test('a preference no rule can express is turned down', () => {
	const reasons = [
		// Lowering capitals would also lower them at the start of a sentence.
		prefer('toward', 'Toward'),
		// Nothing in the source backs this up.
		prefer('Dalinar', 'Dalinor'),
		// A comma would end the alternative it sits in.
		prefer('Kaladin', 'Kal, adin'),
		// Weir reads this word as a part of speech, not as the word itself.
		prefer('Kaladin', 'NOUN'),
	].map((preference) => buildRule(preference, story, new Set()));

	for (const result of reasons) {
		assert.ok(!('source' in result));
		assert.equal(result.reason, 'invalid');
	}
});

test('a dictionary is only written when there are terms', () => {
	assert.equal(buildDictionary([]).size, 0);

	const files = buildDictionary([
		{ word: 'bridgemen', partOfSpeech: 'noun' },
		{ word: 'Kaladin', partOfSpeech: 'properNoun' },
	]);

	assert.equal(files.get('dictionary.dict'), '2\nKaladin/OgA\nbridgemen/NgA\n');
	assert.ok(files.has('annotations.json'));
});

test('a pack is generated, and Harper turns down the rules that are wrong', async () => {
	const provider: InferenceProvider = async () => ({
		words: [
			{ word: 'Kaladin', verdict: 'term', partOfSpeech: 'properNoun' },
			{ word: 'Stormfather', verdict: 'term', partOfSpeech: 'properNoun' },
			{ word: 'bridgemen', verdict: 'term', partOfSpeech: 'noun' },
		],
		preferences: [
			{ prefer: 'Stormfather', insteadOf: ['Storm Father'], kind: 'spelling' },
			// The source itself says "toward", so this would correct the author.
			{ prefer: 'beside', insteadOf: ['toward'], kind: 'wordChoice' },
			// The correction holds the form it corrects, so it would never stop matching.
			{ prefer: 'the Shattered Plains', insteadOf: ['Shattered Plains'], kind: 'spelling' },
		],
	});

	const { files, report } = await generateWeirpack({
		source: story,
		provider,
		createLinter,
		manifest,
		lintOptions: { language: 'plaintext' },
	});

	assert.deepEqual(report.rules, ['UseStormfather']);
	assert.deepEqual(
		report.rejected.map(({ name, reason }) => [name, reason]),
		[
			['UseTheShatteredPlains', 'tests'],
			['UseBeside', 'firesOnSource'],
		],
	);
	assert.deepEqual([...files.keys()].sort(), [
		'UseStormfather.weir',
		'annotations.json',
		'dictionary.dict',
		'manifest.json',
	]);

	assert.ok(report.lintsBefore.spelling > 0);
	assert.equal(report.lintsAfter.total, 0);
});

test('a habit of punctuation becomes a rule without asking the model', async () => {
	const text =
		'He ran—and fell. She came—and went. “I thought—” she said. Sales rose 10 percent, then 3 percent.';
	const rules = buildHabitRules(text, new Set());

	assert.deepEqual(
		rules.map((rule) => rule.name),
		['UseEmDash', 'UsePercent'],
	);
	assert.deepEqual(rules[0].preference, {
		prefer: 'word—word',
		insteadOf: ['word — word', 'word – word', 'word--word', 'word -- word'],
		kind: 'punctuation',
	});

	// Each rule passes its own tests and leaves the author's text alone.
	const { passed, rejected } = await gateRules(rules, text, createLinter);
	assert.deepEqual(rejected, []);
	assert.equal(passed.length, 2);
});

test('an author with no one habit gets no rule for it', () => {
	// Two styles of dash, and a single percent sign, are not habits.
	const mixed = 'He ran—and fell. She came — and went. Sales rose 10% that year.';
	assert.deepEqual(buildHabitRules(mixed, new Set()), []);

	// A style the author also uses now and then is left out of the rule.
	const mostly = `${'He ran—and fell. '.repeat(12)}She came -- and went.`;
	const [rule] = buildHabitRules(mostly, new Set());
	assert.deepEqual(rule.preference.insteadOf, ['word — word', 'word – word', 'word--word']);
});
