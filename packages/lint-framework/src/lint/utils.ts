import Color from 'colorjs.io';

/** Get the text color that best contrasts with a background of the provided color. */
export function getContrastingTextColor(color: string): 'black' | 'white' {
	const c = new Color(color);
	return c.contrast('black', 'WCAG21') > c.contrast('white', 'WCAG21') ? 'black' : 'white';
}
