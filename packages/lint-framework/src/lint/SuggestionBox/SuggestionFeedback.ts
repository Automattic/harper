import { h } from 'virtual-dom';
import type { FeedbackDraft } from '../SuggestionFeedback';

const ratings = [1, 2, 3, 4, 5];
const star = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2.1 15.14 8.46 22.17 9.48 17.08 14.44 18.28 21.44 12 18.14 5.72 21.44 6.92 14.44 1.83 9.48 8.86 8.46Z"/></svg>`;

/** Leave the textareas uncontrolled so layout updates preserve edits and selection. */
export function suggestionFeedback(draft: FeedbackDraft, saveCursorState: () => void) {
	const { rating, status } = draft;
	const sent = status === 'sent';
	const sending = status === 'sending';
	return h(
		'section',
		{
			key: draft.key,
			className: 'harper-feedback',
			onpointerdown: (event: PointerEvent) => {
				const root = (event.currentTarget as HTMLElement).getRootNode() as ShadowRoot;
				if (document.activeElement !== root.host) saveCursorState();
			},
			onkeydown: (event: KeyboardEvent) => {
				if (event.key !== 'Escape') event.stopPropagation();
			},
		},
		[
			h(
				'div',
				{ id: 'harper-feedback-question', className: 'harper-feedback-question' },
				'How helpful was this suggestion?',
			),
			h(
				'div',
				{
					className: 'harper-feedback-stars',
					attributes: { role: 'radiogroup', 'aria-labelledby': 'harper-feedback-question' },
				},
				[
					...ratings.map((value) =>
						h(
							'label',
							{
								className: 'harper-feedback-star',
								attributes: { 'data-score': `${value} of 5` },
							},
							[
								h(
									'input',
									{
										type: 'radio',
										name: 'harper-rating',
										checked: rating === value,
										disabled: draft.locked,
										attributes: { 'aria-label': `${value} out of 5` },
										onchange: () => draft.select(value),
									},
									[],
								),
								h('span', { innerHTML: star }, []),
							],
						),
					),
					h(
						'span',
						{ className: 'harper-feedback-score', attributes: { 'aria-hidden': 'true' } },
						rating ? `${rating} of 5` : '',
					),
				],
			),
			h('div', { className: 'harper-feedback-more', hidden: !rating }, [
				h('div', { className: 'harper-feedback-content' }, [
					h('label', { htmlFor: 'harper-feedback-note', hidden: sent }, [
						'Anything else to add? ',
						h('small', {}, 'Optional'),
					]),
					h(
						'textarea',
						{
							id: 'harper-feedback-note',
							rows: 3,
							spellcheck: false,
							hidden: sent,
							disabled: sending,
						},
						[],
					),
					...(draft.initialContext === undefined || sent
						? []
						: [
								h('label', { htmlFor: 'harper-feedback-context' }, 'Text to share (optional)'),
								h(
									'textarea',
									{
										id: 'harper-feedback-context',
										rows: 3,
										defaultValue: draft.initialContext,
										spellcheck: false,
										disabled: sending,
									},
									[],
								),
							]),
					h(
						'p',
						{ className: 'harper-feedback-notice', hidden: sent },
						draft.initialContext === undefined
							? 'Send shares the rating, comment, rule ID, build commit, and hashes of all installed Weirpacks.'
							: 'Send shares the rating, comment, text shown above, rule ID, build commit, and hashes of all installed Weirpacks.',
					),
					h(
						'div',
						{ attributes: { role: 'status' } },
						sent
							? 'Feedback sent. Thank you!'
							: status === 'failed'
								? 'Could not send feedback. Try again.'
								: '',
					),
					h('footer', { hidden: sent }, [
						h(
							'button',
							{
								className: 'harper-btn harper-feedback-cancel',
								type: 'button',
								disabled: sending,
								onclick: (event: MouseEvent) => {
									const section = (event.currentTarget as HTMLElement).closest<HTMLElement>(
										'.harper-feedback',
									)!;
									section.querySelectorAll('textarea').forEach((field) => {
										field.value = field.defaultValue;
									});
									draft.select(0);
									section.querySelector('input')!.focus({ preventScroll: true });
								},
							},
							'Cancel',
						),
						h(
							'button',
							{
								className: 'harper-btn harper-feedback-send',
								type: 'button',
								disabled: sending || !rating,
								onclick: (event: MouseEvent) => {
									// The host page can dispatch events in this shadow root.
									if (!event.isTrusted) return;
									const section = (event.currentTarget as HTMLElement).closest('.harper-feedback');
									void draft.send(
										section?.querySelector<HTMLTextAreaElement>('#harper-feedback-note')?.value ??
											'',
										section?.querySelector<HTMLTextAreaElement>('#harper-feedback-context')?.value,
									);
								},
							},
							sending ? 'Sending…' : 'Send',
						),
					]),
				]),
			]),
		],
	);
}

export const suggestionFeedbackStyles = `
.harper-feedback {
 --harper-feedback-text:#57606a; --harper-feedback-border:#d0d7de;
 --harper-feedback-hover:#f6f8fa;
 border-top:1px solid var(--harper-feedback-border); padding:8px 10px; line-height:17px;
}
@media (prefers-color-scheme:dark) {
 .harper-feedback {
  --harper-feedback-text:#8b949e; --harper-feedback-border:#30363d;
  --harper-feedback-hover:#21262d;
 }
}
.harper-feedback-question { font-weight:600; text-wrap:balance; }
.harper-feedback-stars { position:relative; display:flex; align-items:center; justify-content:space-between; margin:5px -4px 0; }
.harper-feedback-star > * { grid-area:1 / 1; }
.harper-feedback-star input { width:100%; height:100%; margin:0; opacity:0; cursor:pointer; }
.harper-feedback-star span { pointer-events:none; }
.harper-feedback-star:has(:focus-visible),
.harper-feedback textarea:focus-visible,
.harper-feedback button:focus-visible {
 outline:2px solid var(--harper-feedback-accent); outline-offset:0;
 box-shadow:0 0 0 3px var(--harper-feedback-text);
}
.harper-feedback-star { background:transparent; border:0; padding:0; display:grid; place-items:center; width:30px; height:28px; border-radius:6px; color:var(--harper-feedback-text); }
.harper-feedback-star svg { width:21px; height:21px; stroke:currentColor; stroke-width:1.6; fill:none; stroke-linejoin:round; }
.harper-feedback-stars:not(:has(.harper-feedback-star:hover)) .harper-feedback-star:is(:has(:checked),:has(~ label :checked)) svg,
.harper-feedback-star:is(:hover,:has(~ .harper-feedback-star:hover)) svg { fill:var(--harper-feedback-accent); stroke:var(--harper-feedback-accent); }
.harper-feedback-star:hover { background:var(--harper-feedback-hover); }
.harper-feedback-score { display:none; margin-left:auto; margin-right:5px; color:var(--harper-feedback-text); font-size:12px; }
.harper-feedback-more { margin-top:8px; }
.harper-feedback-more label { display:flex; justify-content:space-between; flex-wrap:wrap; gap:0 4px; font-size:11px; }
.harper-feedback small { color:var(--harper-feedback-text); font-size:11px; }
.harper-feedback textarea {
 display:block; width:100%; height:48px; border:1px solid var(--harper-feedback-border); background:transparent; color:inherit;
 border-radius:6px; padding:6px 8px; margin-top:4px; resize:none; font:inherit; color-scheme:light dark;
}
.harper-feedback-notice { color:var(--harper-feedback-text); font-size:12px; margin:6px 0 7px; }
.harper-feedback footer { display:flex; justify-content:flex-end; gap:7px; }
.harper-feedback .harper-feedback-cancel { background:transparent; color:var(--harper-feedback-text); font-weight:400; }
.harper-feedback .harper-feedback-send { background:var(--harper-feedback-accent); color:var(--harper-feedback-send-text); min-width:66px; }
.harper-feedback .harper-feedback-send:hover { filter:none; }
.harper-feedback .harper-feedback-send:disabled { background:var(--harper-feedback-hover); color:var(--harper-feedback-text); border:1px solid var(--harper-feedback-border); cursor:default; filter:none; transform:none; }
.harper-feedback [hidden] { display:none; }
@media (max-width:421px) {
 .harper-with-feedback .harper-flyout {
  max-height:min(400px, calc(100vh - 22px - var(--harper-list-height, (100vh - 22px) / 2)));
 }
}
@media (min-width:478px) {
 .harper-with-feedback:not(.harper-popup-wide) .harper-flyout { width:246px; }
 .harper-feedback { padding-block:10px; }
 .harper-feedback-stars { justify-content:flex-start; gap:4px; margin-top:7px; }
 .harper-feedback-star { width:31px; height:30px; }
 .harper-feedback-star svg { width:23px; height:23px; }
 .harper-feedback-stars:not(:has(.harper-feedback-star:hover)) .harper-feedback-score:not(:empty) { display:block; }
 .harper-feedback-star:hover::after {
  content:attr(data-score); position:absolute; right:5px; top:50%; transform:translateY(-50%);
  color:var(--harper-feedback-text); font-size:12px; pointer-events:none;
 }
 .harper-feedback-more { margin-top:9px; }
 .harper-feedback-more label { font-size:13px; font-weight:700; }
 .harper-feedback textarea { height:56px; }
 .harper-feedback-notice { margin:8px 0 9px; }
 .harper-feedback .harper-btn { min-height:30px; }
 .harper-feedback .harper-feedback-send { min-width:72px; }
}
@media (prefers-reduced-motion:no-preference) {
 .harper-feedback-more:not([hidden]) { display:grid; grid-template-rows:1fr; animation:harper-feedback-reveal 240ms cubic-bezier(.22,.75,.28,1); }
 .harper-feedback-content { min-height:0; overflow:clip; overflow-clip-margin:4px; }
 @keyframes harper-feedback-reveal {
  from { grid-template-rows:0fr; margin-top:0; opacity:0; transform:translateY(-4px); }
  to { grid-template-rows:1fr; opacity:1; transform:translateY(0); }
 }
}
`;
