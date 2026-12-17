import { type LintOptions, packWeirpackFiles } from 'harper.js';
import type { GeneratedRule, LinterFactory, Rejection } from './types.ts';

/** A manifest that is only ever read by the gate's own linter. */
const GATE_MANIFEST = JSON.stringify({
	author: 'Weir Studio',
	version: '0.0.0',
	description: 'A rule on trial.',
	license: 'MIT',
});

export type GateResult = {
	passed: GeneratedRule[];
	rejected: Rejection[];
};

/**
 * Keep only the rules that are safe to hand to the author.
 *
 * A rule passes when it compiles, its own tests pass, and it finds nothing to correct in
 * the source text. The source is the author's own writing, so a rule that would change it
 * is wrong about the author, however plausible it looks.
 *
 * Rules are tried one at a time, because Harper does not say which rule of a pack failed
 * to compile.
 */
export async function gateRules(
	rules: GeneratedRule[],
	source: string,
	createLinter: LinterFactory,
	options: LintOptions = {},
): Promise<GateResult> {
	const linter = createLinter();
	const rejected: Rejection[] = [];
	const loaded: GeneratedRule[] = [];

	try {
		// With every stock rule off, whatever the linter reports comes from a rule on trial.
		const config = await linter.getDefaultLintConfig();
		for (const rule of Object.keys(config)) {
			config[rule] = false;
		}
		await linter.setLintConfig(config);

		for (const rule of rules) {
			const pack = packWeirpackFiles(
				new Map([
					['manifest.json', GATE_MANIFEST],
					[`${rule.name}.weir`, rule.source],
				]),
			);

			try {
				const failures = await linter.loadWeirpackFromBytes(pack);
				const failed = failures?.[rule.name] ?? [];

				if (failed.length) {
					const { expected, got } = failed[0];
					rejected.push({
						name: rule.name,
						reason: 'tests',
						detail: `Expected "${expected}" but got "${got}".`,
					});
				} else {
					loaded.push(rule);
				}
			} catch (error) {
				rejected.push({ name: rule.name, reason: 'compile', detail: String(error) });
			}
		}

		const lints = await linter.organizedLints(source, { ...options, dedup: false });
		const passed: GeneratedRule[] = [];

		for (const rule of loaded) {
			const hits = lints[rule.name] ?? [];

			// What the author stated holds even where the source breaks it.
			if (hits.length && !rule.preference.stated) {
				const found = [...new Set(hits.map((hit) => hit.get_problem_text()))].slice(0, 3);
				rejected.push({
					name: rule.name,
					reason: 'firesOnSource',
					detail: `The source text itself has ${found.map((text) => `"${text}"`).join(', ')}.`,
				});
			} else {
				passed.push(rule);
			}
		}

		return { passed, rejected };
	} finally {
		await linter.dispose();
	}
}
