import { SuggestionKind } from 'harper-wasm';
import { expect, test } from 'vitest';
import { binary } from './binaries/binary';
import type LinterInterface from './Linter';
import LocalLinter from './LocalLinter';
import WorkerLinter from './WorkerLinter';
import { packWeirpackFiles } from './weirpack';

function randomString(length: number): string {
	const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
	let result = '';
	for (let i = 0; i < length; i++) {
		result += chars.charAt(Math.floor(Math.random() * chars.length));
	}
	return result;
}

function createTestWeirpack(): Map<string, string> {
	const manifest = `{
    "name": "Test Weirpack",
    "author": "Anonymous",
    "version": "0.1.0",
    "description": "",
    "license": "MIT"
  }`;

	const annotations = `
    {
    	"affixes": {
    	},
    	"properties": {
    	}
    }
  `;

	const dict = '1000\n\n';

	const pack = new Map();

	pack.set('annotations.json', annotations);
	pack.set('manifest.json', manifest);
	pack.set('dictionary.dict', dict);

	return pack;
}

const WEIRPACK_PASS_BASE64 =
	'UEsDBBQAAAAIAFR7LFx+V+AhbQAAAIgAAAANAAAAbWFuaWZlc3QuanNvbi2MMQuDMBBG9/yKI3MJdnXrWNBNcE7iaQ9DLlxil+J/l5iO33u876cAtD3Kh0X3oCfMBV5tPqr6omTiWF1nOvNsdMHshVL5m7uakSRZv8PKAjPLjjJQLCjgAjsIbBeKm2kHgTzGjDUe35NW5wVQSwMEFAAAAAgAVHssXLV8hxV2AAAAoQAAABUAAABXZWlycGFja1Rlc3RSdWxlLndlaXJNzrENwzAMBMBeUxDskx0yQMoMQEtvh7BECaKMePwYdorgyz/gH3vrVESNJrEjIWQMKnCXBcQvB4036APtTeJKHS1LRIGNO582wWPXNrQa8eNPbhk0104DPtSWH1/VEvFTPSJnMdTNr2JCrMcu8XXkNuuOxOELUEsBAhQDFAAAAAgAVHssXH5X4CFtAAAAiAAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwECFAMUAAAACABUeyxctXyHFXYAAAChAAAAFQAAAAAAAAAAAAAAgAGYAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyUEsFBgAAAAACAAIAfgAAAEEBAAAAAA==';
const WEIRPACK_FAIL_BASE64 =
	'UEsDBBQAAAAIABtOLVw9tWbJYgAAAH0AAAANAAAAbWFuaWZlc3QuanNvbi3LMQ9AMBCG4d2vuHSWhtVmNNgk5qYOF01J7zCI/07V+H1P3isDUGaXeQ2qAtUhC9Rp5pEODEyrj1boQpfpHZBtoE1++aoeKWzGLnCSzDAacuQnkJdYp8qRRc8Yi7bpVHY/UEsDBBQAAAAIABtOLVylaCfNfgAAALkAAAAVAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyTY5RDsIwDEP/e4oo/3AHDsAnB+g6b0Rr06rJxI7PYICQf6z4WTG21qlEURqi7gohw6nALM4gvhnI76AHpLeYFupoOSYUqJ/5zY6w1KW5VCW+/JFrBk21k8NcdP7gi+hIfBVLyDkq6mpHMCDV/S/xMeQ0yYaRQ3jVv0f+mfAEUEsBAhQDFAAAAAgAG04tXD21ZsliAAAAfQAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwECFAMUAAAACAAbTi1cpWgnzX4AAAC5AAAAFQAAAAAAAAAAAAAAgAGNAAAAV2VpcnBhY2tUZXN0UnVsZS53ZWlyUEsFBgAAAAACAAIAfgAAAD4BAAAAAA==';

function base64ToBytes(value: string): Uint8Array {
	const raw = atob(value);
	const bytes = new Uint8Array(raw.length);
	for (let i = 0; i < raw.length; i++) {
		bytes[i] = raw.charCodeAt(i);
	}
	return bytes;
}

/** Check a rule's lint count and free all returned lint objects. */
async function expectRuleLintCount(
	linter: LinterInterface,
	text: string,
	ruleName: string,
	expectedCount: number,
): Promise<void> {
	const groups = await linter.organizedLints(text);
	try {
		expect(groups[ruleName]).toHaveLength(expectedCount);
	} finally {
		Object.values(groups)
			.flat()
			.forEach((lint) => {
				lint.free();
			});
	}
}

const linters = {
	WorkerLinter: WorkerLinter,
	LocalLinter: LocalLinter,
};

for (const [linterName, Linter] of Object.entries(linters)) {
	test(`${linterName} returns pending rewrites without inference and ignores their application`, async () => {
		const linter = new Linter({ binary });
		try {
			expect(await linter.doBackgroundTasks()).toBe(false);
			const pack = createTestWeirpack();
			pack.set(
				'DeferredRewrite.weir',
				`expr main banana
let message "Rewrite this word."
let description "Test deferred rewrites."
let kind "Style"
let strategy "AutoregressiveReplacement"
let becomes "missing"`,
			);
			expect(await linter.loadWeirpackFromBytes(packWeirpackFiles(pack))).toBeUndefined();
			const lints = await linter.lint('banana');
			const lint = lints.find((lint) => lint.message() === 'Rewrite this word.');
			expect(lint).toBeDefined();
			const suggestion = lint!.suggestions()[0];
			expect(suggestion.kind()).toBe(SuggestionKind.Pending);
			expect(suggestion.get_replacement_text()).toBe('');
			expect(await linter.applySuggestion('banana', lint!, suggestion)).toBe('banana');
			// A missing model fails once without looping or changing returned suggestions.
			expect(await linter.doBackgroundTasks()).toBe(false);
			expect(suggestion.kind()).toBe(SuggestionKind.Pending);
			suggestion.free();
			lints.forEach((lint) => {
				lint.free();
			});
			const groups = await linter.organizedLints('banana');
			const pending = groups.DeferredRewrite[0].suggestions()[0];
			expect(pending.kind()).toBe(SuggestionKind.Pending);
			pending.free();
			Object.values(groups)
				.flat()
				.forEach((lint) => {
					lint.free();
				});
			expect(await linter.doBackgroundTasks()).toBe(false);
		} finally {
			await linter.dispose();
		}
		expect(await linter.doBackgroundTasks()).toBe(false);
	});

	test(`${linterName} detects repeated words`, async () => {
		const linter = new Linter({ binary });

		const lints = await linter.lint('The the problem is');

		expect(lints.length).toBe(1);

		await linter.dispose();
	});

	test(`${linterName} emits organized lints the same as it emits normal lints`, async () => {
		const linter = new Linter({ binary });
		const source = 'The the problem is...';

		const lints = await linter.lint(source);
		expect(lints.length).toBeGreaterThan(0);

		const organized = await linter.organizedLints(source);
		const normal = await linter.lint(source);

		const flattened = [];
		for (const [_, value] of Object.entries(organized)) {
			flattened.push(...value);
		}

		expect(flattened.length).toBe(2);
		expect(flattened.length).toBe(normal.length);

		const item = flattened[0];
		expect(item.message().length).not.toBe(0);

		await linter.dispose();
	});

	test(`${linterName} deduplicates no more lints than raw lint output`, async () => {
		const linter = new Linter({ binary });

		const source = 'outstandin g';
		const defaultLints = await linter.lint(source);
		const explicitLints = await linter.lint(source, { dedup: true });
		const rawLints = await linter.lint(source, { dedup: false });

		expect(explicitLints.length).toBe(defaultLints.length);
		expect(defaultLints.length).toBeLessThanOrEqual(rawLints.length);

		await linter.dispose();
	}, 120000);

	test(`${linterName} deduplicates no more lints than raw organized output`, async () => {
		const linter = new Linter({ binary });

		const source = 'outstandin g';
		const defaultLints = Object.values(await linter.organizedLints(source)).flat();
		const explicitLints = Object.values(
			await linter.organizedLints(source, { dedup: true }),
		).flat();
		const rawLints = Object.values(await linter.organizedLints(source, { dedup: false })).flat();

		expect(explicitLints.length).toBe(defaultLints.length);
		expect(defaultLints.length).toBeLessThanOrEqual(rawLints.length);

		await linter.dispose();
	}, 120000);

	test(`${linterName} detects repeated words with multiple synchronous requests`, async () => {
		const linter = new Linter({ binary });

		const promises = [
			linter.lint('The problem is that that'),
			linter.lint('The problem is'),
			linter.lint('The the problem is'),
		];

		const results = await Promise.all(promises);

		expect(results[0].length).toBe(1);
		expect(results[0][0].suggestions().length).toBe(1);
		expect(results[1].length).toBe(0);
		expect(results[2].length).toBe(1);

		await linter.dispose();
	});

	test(`${linterName} detects repeated words with concurrent requests`, async () => {
		const linter = new Linter({ binary });

		const promises = [
			linter.lint('The problem is that that'),
			linter.lint('The problem is'),
			linter.lint('The the problem is'),
		];

		const results = await Promise.all(promises);

		expect(results[0].length).toBe(1);
		expect(results[0][0].suggestions().length).toBe(1);
		expect(results[1].length).toBe(0);
		expect(results[2].length).toBe(1);

		await linter.dispose();
	});

	test(`${linterName} detects lorem ipsum paragraph as not english`, async () => {
		const linter = new Linter({ binary });

		const result = await linter.isLikelyEnglish(
			'Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.',
		);

		expect(result).toBeTypeOf('boolean');
		expect(result).toBe(false);

		await linter.dispose();
	});

	test(`${linterName} can ignore non-English text in lint outputs`, async () => {
		const linter = new Linter({ binary });
		const source =
			'En la mañana, como a dish de los huevos, un poquito of tocino, y a lot of leche.';

		const defaultLints = await linter.lint(source, { language: 'plaintext' });
		const englishOnlyLints = await linter.lint(source, {
			language: 'plaintext',
			isolateEnglish: true,
		});
		const defaultOrganizedLints = Object.values(
			await linter.organizedLints(source, { language: 'plaintext' }),
		).flat();
		const englishOnlyOrganizedLints = Object.values(
			await linter.organizedLints(source, {
				language: 'plaintext',
				isolateEnglish: true,
			}),
		).flat();

		expect(defaultLints.length).toBeGreaterThan(0);
		expect(defaultOrganizedLints.length).toBeGreaterThan(0);
		expect(englishOnlyLints).toHaveLength(0);
		expect(englishOnlyOrganizedLints).toHaveLength(0);

		await linter.dispose();
	});

	test(`${linterName} can run setup without issues`, async () => {
		const linter = new Linter({ binary });

		await linter.setup();
	});

	test(`${linterName} contains configuration option for repetition`, async () => {
		const linter = new Linter({ binary });

		const lintConfig = await linter.getLintConfig();
		expect(lintConfig).toHaveProperty('RepeatedWords');

		await linter.dispose();
	});

	test(`${linterName} can set its configuration away and to default`, async () => {
		const linter = new Linter({ binary });

		let lintConfig = await linter.getLintConfig();

		for (const key of Object.keys(lintConfig)) {
			lintConfig[key] = true;
		}

		await linter.setLintConfig(lintConfig);
		lintConfig = await linter.getLintConfig();

		for (const key of Object.keys(lintConfig)) {
			lintConfig[key] = null;
		}

		await linter.setLintConfig(lintConfig);
		lintConfig = await linter.getLintConfig();

		for (const key of Object.keys(lintConfig)) {
			expect(lintConfig[key]).toBe(null);
		}

		await linter.dispose();
	});

	test(`${linterName} can both get and set its configuration`, async () => {
		const linter = new Linter({ binary });

		let lintConfig = await linter.getLintConfig();

		for (const key of Object.keys(lintConfig)) {
			lintConfig[key] = true;
		}

		await linter.setLintConfig(lintConfig);
		lintConfig = await linter.getLintConfig();

		for (const key of Object.keys(lintConfig)) {
			expect(lintConfig[key]).toBe(true);
		}

		await linter.dispose();
	});

	test(`${linterName} can make things title case`, async () => {
		const linter = new Linter({ binary });

		const titleCase = await linter.toTitleCase('this is a test for making titles');

		expect(titleCase).toBe('This Is a Test for Making Titles');

		await linter.dispose();
	});

	test(`${linterName} can get rule descriptions`, async () => {
		const linter = new Linter({ binary });

		const descriptions = await linter.getLintDescriptions();

		expect(descriptions).toBeTypeOf('object');

		await linter.dispose();
	});

	test(`${linterName} can get rule descriptions in HTML.`, async () => {
		const linter = new Linter({ binary });

		const descriptions = await linter.getLintDescriptionsHTML();

		expect(descriptions).toBeTypeOf('object');

		await linter.dispose();
	});

	test(`${linterName} rule descriptions are not empty`, async () => {
		const linter = new Linter({ binary });

		const descriptions = await linter.getLintDescriptions();

		for (const value of Object.values(descriptions)) {
			expect(value).toBeTypeOf('string');
			expect(value).not.toHaveLength(0);
		}

		await linter.dispose();
	});

	test(`${linterName} default lint config has no null values`, async () => {
		const linter = new Linter({ binary });

		const lintConfig = await linter.getDefaultLintConfig();

		for (const value of Object.values(lintConfig)) {
			expect(value).not.toBeNull();
		}

		await linter.dispose();
	});

	test(`${linterName} can get structured lint config`, async () => {
		const linter = new Linter({ binary });

		const structuredConfig = await linter.getStructuredLintConfig();
		const firstGroup = structuredConfig.settings.find((setting) => 'Group' in setting);

		expect(structuredConfig).toBeTypeOf('object');
		expect(structuredConfig.settings).toBeTypeOf('object');
		expect(structuredConfig.settings.length).toBeGreaterThan(0);
		expect(firstGroup && 'Group' in firstGroup).toBe(true);
		if (!firstGroup || !('Group' in firstGroup)) {
			throw new Error('Expected at least one group in the structured config.');
		}
		expect(firstGroup.Group.description).toBeTypeOf('string');
		expect(firstGroup.Group.description.length).toBeGreaterThan(0);

		await linter.dispose();
	});

	test(`${linterName} structured lint config JSON parses`, async () => {
		const linter = new Linter({ binary });

		const json = await linter.getStructuredLintConfigJSON();
		const structuredConfig = JSON.parse(json);

		expect(structuredConfig).toBeTypeOf('object');
		expect(structuredConfig.settings).toBeTypeOf('object');

		await linter.dispose();
	});

	test(`${linterName} structured lint config JSON and object agree`, async () => {
		const linter = new Linter({ binary });

		const json = await linter.getStructuredLintConfigJSON();
		const object = await linter.getStructuredLintConfig();

		expect(object).toBeTypeOf('object');
		expect(json).toBeTypeOf('string');
		expect(object).toEqual(JSON.parse(json));

		await linter.dispose();
	});

	test(`${linterName} can generate lint context hashes`, async () => {
		const linter = new Linter({ binary });
		const source = 'This is an test.';

		const lints = await linter.lint(source);

		expect(lints.length).toBeGreaterThanOrEqual(1);

		await linter.contextHash(source, lints[0]);

		await linter.dispose();
	});

	test(`${linterName} can ignore lints`, async () => {
		const linter = new Linter({ binary });
		const source = 'This is an test.';

		const firstRound = await linter.lint(source);

		expect(firstRound.length).toBeGreaterThanOrEqual(1);

		await linter.ignoreLint(source, firstRound[0]);

		const secondRound = await linter.lint(source);

		expect(secondRound.length).toBeLessThan(firstRound.length);
		await linter.dispose();
	});

	test(`${linterName} can ignore multiple lints`, async () => {
		const linter = new Linter({ binary });
		const source = 'This is an test of exprting lints.';

		const firstRound = await linter.lint(source);

		expect(firstRound.length).toBeGreaterThanOrEqual(2);

		await linter.ignoreLints(source, firstRound);

		const secondRound = await linter.lint(source);

		expect(secondRound.length).toBe(0);
		await linter.dispose();
	});

	test(`${linterName} can ignore lints with hashes`, async () => {
		const linter = new Linter({ binary });
		const source = 'This is an test.';

		const firstRound = await linter.lint(source);

		expect(firstRound.length).toBeGreaterThanOrEqual(1);

		const hash = await linter.contextHash(source, firstRound[0]);
		await linter.ignoreLintHash(hash);

		const secondRound = await linter.lint(source);

		expect(secondRound.length).toBeLessThan(firstRound.length);
		await linter.dispose();
	});

	test(`${linterName} can ignore larger lints to reveal smaller ones`, async () => {
		const linter = new Linter({ binary });
		const source = `This is a really long sentensd with some errorz in it, which in an old version of Harper, would get removedd when the bigger "Long Sentences" lint was ignored, that isn't what we woant, so we are writing a test for that exact problem.`;

		const firstRound = await linter.lint(source);

		expect(firstRound.length).toBeGreaterThanOrEqual(1);

		await linter.ignoreLint(source, firstRound[0]);

		const secondRound = await linter.lint(source);

		expect(secondRound.length).toBe(4);

		await linter.dispose();
	});

	test(`${linterName} can reimport ignored lints.`, async () => {
		const source = 'This is an test of exprting lints.';

		const firstLinter = new Linter({ binary });

		const firstLints = await firstLinter.lint(source);

		for (const lint of firstLints) {
			await firstLinter.ignoreLint(source, lint);
		}

		const exported = await firstLinter.exportIgnoredLints();

		/// Create a new instance and reimport the lints.
		const secondLinter = new Linter({ binary });
		await secondLinter.importIgnoredLints(exported);

		const secondLints = await secondLinter.lint(source);

		expect(firstLints.length).toBeGreaterThan(secondLints.length);
		expect(secondLints.length).toBe(0);

		await firstLinter.dispose();
		await secondLinter.dispose();
	});

	test(`${linterName} can add words to the dictionary`, async () => {
		const source = 'asdf is not a word';

		const linter = new Linter({ binary });
		let lints = await linter.lint(source);

		expect(lints).toHaveLength(1);

		await linter.importWords(['asdf']);
		lints = await linter.lint(source);

		expect(lints).toHaveLength(0);

		await linter.dispose();
	});

	test(`${linterName} allows correct capitalization of "United States"`, async () => {
		const linter = new Linter({ binary });
		const lints = await linter.lint('The United States is a big country.');

		expect(lints).toHaveLength(0);

		await linter.dispose();
	});

	test(`${linterName} can summarize simple stat records`, async () => {
		const linter = new Linter({ binary });
		linter.setup();

		const source = 'This is an test.';

		const lints = await linter.lint(source);

		const lint = lints[0];

		expect(lint).not.toBeNull();

		const sug = lint.suggestions()[0];

		expect(sug).not.toBeNull();

		const applied = await linter.applySuggestion(source, lint, sug);

		expect(applied).toBe('This is a test.');

		const summary = await linter.summarizeStats();
		expect(summary).toBeTypeOf('object');

		await linter.dispose();
	});

	test(`${linterName} can save and restore stat records`, async () => {
		const linter = new Linter({ binary });
		linter.setup();

		const source = 'This is an test.';

		const lints = await linter.lint(source);

		const lint = lints[0];

		expect(lint).not.toBeNull();

		const sug = lint.suggestions()[0];

		expect(sug).not.toBeNull();

		const applied = await linter.applySuggestion(source, lint, sug);

		expect(applied).toBe('This is a test.');

		const stats = await linter.generateStatsFile();

		const newLinter = new Linter({ binary });
		await newLinter.importStatsFile(stats);

		await linter.dispose();
	});

	test(`${linterName} emits the correct span indices`, async () => {
		const text = '✉️👋👍✉️🚀✉️🌴 This is to show the offset issue sdssda is it there?';

		const linter = new LocalLinter({ binary });
		const lints = await linter.lint(text);

		const span = lints[0].span();

		expect(span.start).toBe(48);
		expect(span.end).toBe(54);

		expect(text.slice(span.start, span.end)).toBe('sdssda');

		await linter.dispose();
	});

	test(`${linterName} lints headings when forced to mark them as such`, async () => {
		const text = 'This sentences should be forced to title case.';

		const linter = new LocalLinter({ binary });
		const lints = await linter.lint(text, { forceAllHeadings: true });

		expect(lints.length).toBe(1);

		const lint = lints[0];
		expect(lint.lint_kind()).toBe('Capitalization');
		expect(lint.get_problem_text()).toBe(text);

		await linter.dispose();
	});

	test(`${linterName} lints headings when forced to mark them as such with organized mode`, async () => {
		const text = 'This sentences should be forced to title case.';

		const linter = new LocalLinter({ binary });
		const lints = await linter.organizedLints(text, { forceAllHeadings: true });

		const titleCaseLints = lints.UseTitleCase;
		expect(titleCaseLints).not.toBeUndefined();
		expect(titleCaseLints.length).toBe(1);

		const lint = titleCaseLints[0];
		expect(lint.lint_kind()).toBe('Capitalization');
		expect(lint.get_problem_text()).toBe(text);

		await linter.dispose();
	});

	test(`${linterName} will lint many random strings with a single instance`, async () => {
		const linter = new Linter({ binary });

		for (let i = 0; i < 250; i++) {
			const text = randomString(10);
			const lints = await linter.organizedLints(text);

			expect(lints).not.toBeNull();
		}

		await linter.dispose();
	}, 120000);

	test(`${linterName} can load Weirpacks from a Blob`, async () => {
		const linter = new Linter({ binary });
		await linter.setup();

		const bytes = base64ToBytes(WEIRPACK_PASS_BASE64);
		const arr = new Uint8Array(bytes);
		const blob = new Blob([arr], { type: 'application/zip' });
		const failures = await linter.loadWeirpackFromBlob(blob);

		expect(failures).toBeUndefined();

		const lints = await linter.organizedLints('banana');
		expect(lints.WeirpackTestRule).toHaveLength(1);

		await linter.dispose();
	});

	test(`${linterName} rejects a failing resource pack and accepts its corrected version`, async () => {
		const linter = new Linter({ binary });
		const pack = createTestWeirpack();
		// These placeholder weights are stored in the pack but are not used for inference.
		pack.set('loras/adapter.bpk', 'unused test weights');
		pack.set('loras/adapter.json', JSON.stringify({ rank: 2, alpha: 2 }));
		const rule = `expr main banana
let message "Use apple."
let description "Test resource import."
let becomes "apple"`;
		try {
			pack.set('ResourceRule.weir', `${rule}\ntest "banana" "pear"`);
			expect(await linter.loadWeirpackFromBytes(packWeirpackFiles(pack))).toHaveProperty(
				'ResourceRule',
			);
			expect(await linter.getLintDescriptions()).not.toHaveProperty('ResourceRule');

			pack.set('ResourceRule.weir', `${rule}\ntest "banana" "apple"`);
			expect(await linter.loadWeirpackFromBytes(packWeirpackFiles(pack))).toBeUndefined();
			await expectRuleLintCount(linter, 'banana', 'ResourceRule', 1);
		} finally {
			await linter.dispose();
		}
	}, 30000);

	test(`${linterName} can load Weirpacks from Uint8Array`, async () => {
		const linter = new Linter({ binary });
		await linter.setup();

		const bytes = base64ToBytes(WEIRPACK_PASS_BASE64);
		const failures = await linter.loadWeirpackFromBytes(bytes);

		expect(failures).toBeUndefined();

		const lints = await linter.organizedLints('banana');
		expect(lints.WeirpackTestRule).toHaveLength(1);

		await linter.dispose();
	});

	test.each([
		['importWords', (linter: LinterInterface) => linter.importWords(['anothercustomword'])],
		['clearWords', (linter: LinterInterface) => linter.clearWords()],
	])(
		'%s preserves Weirpack rules after dictionary changes',
		async (_operation, updateDictionary) => {
			const linter = new Linter({ binary });
			try {
				await linter.importWords(['customword']);
				expect(
					await linter.loadWeirpackFromBytes(base64ToBytes(WEIRPACK_PASS_BASE64)),
				).toBeUndefined();
				await expectRuleLintCount(linter, 'banana', 'WeirpackTestRule', 1);

				await updateDictionary(linter);

				await expectRuleLintCount(linter, 'banana', 'WeirpackTestRule', 1);
			} finally {
				await linter.dispose();
			}
		},
	);

	test(`${linterName} rejects Weirpacks with failing tests (Blob)`, async () => {
		const linter = new Linter({ binary });
		await linter.setup();

		const bytes = base64ToBytes(WEIRPACK_FAIL_BASE64);
		const arr = new Uint8Array(bytes);
		const blob = new Blob([arr], { type: 'application/zip' });
		const failures = await linter.loadWeirpackFromBlob(blob);

		expect(failures).toBeTypeOf('object');
		expect(failures?.WeirpackTestRule?.[0]?.expected).toBe('banana');

		const lints = await linter.organizedLints('banana');
		expect(lints.WeirpackTestRule).toBeUndefined();

		await linter.dispose();
	});

	test(`${linterName} rejects Weirpacks with failing tests (Uint8Array)`, async () => {
		const linter = new Linter({ binary });
		await linter.setup();

		const bytes = base64ToBytes(WEIRPACK_FAIL_BASE64);
		const failures = await linter.loadWeirpackFromBytes(bytes);

		expect(failures).toBeTypeOf('object');
		expect(failures?.WeirpackTestRule?.[0]?.expected).toBe('banana');

		const lints = await linter.organizedLints('banana');
		expect(lints.WeirpackTestRule).toBeUndefined();

		await linter.dispose();
	});

	test(`${linterName} can exclude things with Regex in organized lint function.`, async () => {
		const linter = new Linter({ binary });

		const regex = 'errorz';
		const source = 'This text contains errorz.';

		// Without regex, Harper should detect the error.
		let lints = await linter.organizedLints(source);
		let flattened = Object.values(lints).flat();
		expect(flattened).toHaveLength(1);

		// With regex, Harper should not detect the error.
		lints = await linter.organizedLints(source, { regex_mask: regex });
		flattened = Object.values(lints).flat();
		expect(flattened).toHaveLength(0);

		await linter.dispose();
	});

	test(`${linterName} returns correct suggestion for 'ned' with organizedLints.`, async () => {
		const linter = new Linter({ binary });

		const source = "I don't ned it.";
		const lints = await linter.organizedLints(source);
		const flattened = Object.values(lints).flat();

		expect(flattened).toHaveLength(1);

		const suggestions = flattened[0].suggestions().map((s) => s.get_replacement_text());

		expect(suggestions).toContain('need');

		await linter.dispose();
	});

	test(`${linterName} can exclude things with Regex in normal lint function.`, async () => {
		const linter = new Linter({ binary });

		const regex = 'errorz';
		const source = 'This text contains errorz.';

		// Without regex, Harper should detect the error.
		let lints = await linter.lint(source);
		expect(lints).toHaveLength(1);

		// With regex, Harper should not detect the error.
		lints = await linter.lint(source, { regex_mask: regex });
		expect(lints).toHaveLength(0);

		await linter.dispose();
	});

	test(`${linterName} returns correct suggestion for 'ned'.`, async () => {
		const linter = new Linter({ binary });

		const source = "I don't ned it.";
		const lints = await linter.lint(source);

		expect(lints).toHaveLength(1);
		const suggestions = lints[0].suggestions().map((s) => s.get_replacement_text());
		expect(suggestions).toContain('need');

		await linter.dispose();
	});

	test(`${linterName} can load dictionaries from Weirpacks`, async () => {
		const linter = new Linter({ binary });

		const source = 'I adore this akljsfhl group!';

		// Show that the word is marked as misspelled when the Weirpack is not included.
		let lints = await linter.lint(source);
		expect(lints).toHaveLength(1);

		// Load the dictionary
		const weirpack = createTestWeirpack();
		weirpack.set('dictionary.dict', '1000\n\nakljsfhl');
		const packed = packWeirpackFiles(weirpack);
		await linter.loadWeirpackFromBytes(packed);

		// It should pass now that we've included the "word" in the dictionary via the Weirpack.
		lints = await linter.lint(source);
		expect(lints).toHaveLength(0);
	}, 30000);

	test(`${linterName} can request a Typst parser with normal binary.`, async () => {
		const linter = new Linter({ binary });

		const lints = await linter.lint(
			`
= Hello, world!

This is a simple Typst document.

- Item one
- Item two
- Item three
      `,
			{ language: 'typst' },
		);

		expect(lints).toHaveLength(0);
	});
}

// Disabled because it significantly slows down CI
// test('LocalLinters will lint many times with fresh instances', async () => {
// 	for (let i = 0; i < 300; i++) {
// 		const linter = new LocalLinter({ binary });
//
// 		const text = 'This is a grammatically correct sentence.';
// 		const lints = await linter.organizedLints(text);
// 		expect(lints).not.toBeNull();
//
// 		await linter.dispose();
// 	}
// }, 120000);

test('Linters have the same config format', async () => {
	const configs = [];

	for (const Linter of Object.values(linters)) {
		const linter = new Linter({ binary });

		configs.push(await linter.getLintConfig());

		await linter.dispose();
	}

	for (const config of configs) {
		expect(config).toEqual(configs[0]);
		expect(config).toBeTypeOf('object');
	}
});

test('Linters have the same JSON config format', async () => {
	const configs = [];

	for (const Linter of Object.values(linters)) {
		const linter = new Linter({ binary });

		configs.push(await linter.getLintConfigAsJSON());
		await linter.dispose();
	}

	for (const config of configs) {
		expect(config).toEqual(configs[0]);
		expect(config).toBeTypeOf('string');
	}
});
