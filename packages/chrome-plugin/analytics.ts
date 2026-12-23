/** Build-time probabilities for the Chrome and Firefox extensions. */
export type AnalyticsConfig = {
	starRatingOdds: number;
};

/** Reject missing or unexpected settings rather than silently changing what a build collects. */
export function parseAnalyticsConfig(value: unknown): AnalyticsConfig {
	if (
		typeof value !== 'object' ||
		value === null ||
		Object.keys(value).length !== 1 ||
		!('starRatingOdds' in value) ||
		typeof value.starRatingOdds !== 'number' ||
		!Number.isFinite(value.starRatingOdds) ||
		value.starRatingOdds < 0 ||
		value.starRatingOdds > 1
	) {
		throw new Error('analytics.json must contain only starRatingOdds, a number from 0 to 1.');
	}
	return { starRatingOdds: value.starRatingOdds };
}
