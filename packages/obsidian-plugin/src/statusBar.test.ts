import { Dialect } from 'harper.js';
import { expect, test } from 'vitest';
import { formatDialect } from './statusBar';

test.each([
	[Dialect.American, '🇺🇸US', 'US'],
	[Dialect.British, '🇬🇧GB', 'GB'],
	[Dialect.Australian, '🇦🇺AU', 'AU'],
	[Dialect.Canadian, '🇨🇦CA', 'CA'],
	[Dialect.Indian, '🇮🇳IN', 'IN'],
] as const)('Formats the status bar for dialect %s', (dialect, label, code) => {
	expect(formatDialect(dialect)).toBe(label);
	expect(formatDialect(dialect, 'code')).toBe(code);
	expect(formatDialect(dialect, 'logo')).toBe('');
});
