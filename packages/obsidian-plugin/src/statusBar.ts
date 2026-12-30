import { Dialect } from 'harper.js';
import type { StatusBarAppearance } from './State';

const labels = {
	[Dialect.American]: '🇺🇸US',
	[Dialect.British]: '🇬🇧GB',
	[Dialect.Australian]: '🇦🇺AU',
	[Dialect.Canadian]: '🇨🇦CA',
	[Dialect.Indian]: '🇮🇳IN',
};

/** Format the text beside the Harper logo, which remains clickable in every mode. */
export function formatDialect(
	dialect: Dialect,
	appearance: StatusBarAppearance = 'flag-and-code',
): string {
	if (appearance === 'logo') return '';
	const label = labels[dialect] ?? '';
	return appearance === 'code' ? label.slice(-2) : label;
}
