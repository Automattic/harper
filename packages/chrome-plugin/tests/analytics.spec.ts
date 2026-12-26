import { expect, test } from '@playwright/test';
import { createStarRatingSampler } from '../../lint-framework/src/lint/starRating';
import { parseAnalyticsConfig } from '../vite.config';

test('Requires a numeric rating probability and boolean action and context flags in analytics.json', () => {
	for (const starRatingOdds of [0, 0.1, 1]) {
		for (const suggestionActionsEnabled of [true, false]) {
			for (const includeContext of [true, false]) {
				const settings = { starRatingOdds, suggestionActionsEnabled, includeContext };
				expect(parseAnalyticsConfig(settings)).toEqual(settings);
			}
		}
	}
	for (const value of [
		null,
		[],
		{},
		{ starRatingOdds: 0.1 },
		{ starRatingOdds: 0.1, suggestionActionsEnabled: 'true', includeContext: false },
		{ starRatingOdds: 0.1, suggestionActionsEnabled: true },
		{ starRatingOdds: 0.1, suggestionActionsEnabled: true, includeContext: 'true' },
		{ starRatingOdds: 0.1, suggestionActionsEnabled: true, includeContext: false, other: true },
		...[null, false, '0.1', -0.1, 1.01, Number.NaN, Number.POSITIVE_INFINITY].map(
			(starRatingOdds) => ({
				starRatingOdds,
				suggestionActionsEnabled: true,
				includeContext: false,
			}),
		),
	]) {
		expect(() => parseAnalyticsConfig(value)).toThrow('analytics.json');
	}
});

function occurrence(source: HTMLElement, text: string, start: number, rule = 'AnA') {
	return {
		source,
		rule,
		lint: {
			source: text,
			span: { start, end: start + 2 },
			problem_text: text.slice(start, start + 2),
			context_hash: 'same',
			lint_kind: 'Grammar' as const,
			lint_kind_pretty: 'Grammar',
			message_html: '',
			suggestions: [],
		},
	};
}

test('Samples once per occurrence, not per rule, context hash, rectangle or editor', () => {
	const editor = {} as HTMLElement;
	const text = 'An test. An test.';
	const first = occurrence(editor, text, 0);
	const draws = [0.099, 0.1, 0.8, 0];
	const sample = createStarRatingSampler(0.1, () => {
		const next = draws.shift();
		if (next === undefined) throw new Error('Unexpected draw');
		return next;
	});
	expect(sample(first)).toBe(true);
	expect(sample(occurrence(editor, text, 9))).toBe(false);
	expect(sample(occurrence(editor, text, 0))).toBe(true);
	expect(sample(occurrence({} as HTMLElement, text, 0))).toBe(false);
	expect(sample(occurrence(editor, text, 0, 'OtherRule'))).toBe(true);
	expect(sample(occurrence(editor, `New. ${text}`, 5))).toBe(true);
	expect(sample(occurrence(editor, `New. ${text}`, 14))).toBe(false);
	expect(draws).toHaveLength(0);
});

test('A replacement at the same position is a new occurrence', () => {
	const editor = {} as HTMLElement;
	const draws = [0, 0.9];
	const sample = createStarRatingSampler(0.1, () => draws.shift() ?? 0);
	expect(sample(occurrence(editor, 'An test.', 0))).toBe(true);
	expect(sample(occurrence(editor, 'an test.', 0))).toBe(false);
});
