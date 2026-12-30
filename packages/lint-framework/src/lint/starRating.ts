import type { IgnorableLintBox } from './Box';
import type SourceElement from './SourceElement';
import { computeSingleTextEdit, remapSpanForTextEdit } from './spanMapping';
import type { UnpackedSpan } from './unpackLint';

type Choice = { rule: string; span: UnpackedSpan; stars: boolean };

/**
 * Draw once when a lint is first opened. Wrapped rectangles, rerenders and reopened
 * popups share a choice. A rule at a different span or in another editor gets its own draw.
 * Remap untouched spans across edits and forget choices for edited text.
 */
export function createStarRatingSampler(odds: number, random = Math.random) {
	const editors = new WeakMap<SourceElement, { text: string; choices: Choice[] }>();

	return ({ source, rule, lint }: Pick<IgnorableLintBox, 'source' | 'rule' | 'lint'>): boolean => {
		if (!rule || odds === 0) return false;
		if (odds === 1) return true;

		const editor = editors.get(source);
		const edit = editor && computeSingleTextEdit(editor.text, lint.source);
		const choices = edit
			? editor.choices.flatMap((choice) => {
					const span = remapSpanForTextEdit(choice.span, edit);
					return span ? [{ ...choice, span }] : [];
				})
			: (editor?.choices ?? []);
		if (!editor || edit) editors.set(source, { text: lint.source, choices });

		const { start, end } = lint.span;
		const previous = choices.find(
			(choice) => choice.rule === rule && choice.span.start === start && choice.span.end === end,
		);
		if (previous) return previous.stars;

		const stars = random() < odds;
		choices.push({ rule, span: lint.span, stars });
		return stars;
	};
}
