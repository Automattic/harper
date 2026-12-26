import type { UnpackedLint } from './unpackLint';

/** Sample each lint once and submit only after an explicit Send action. */
export type FeedbackConfig = {
	starRatingOdds: number;
	contextForLint?: (lint: UnpackedLint) => string;
	submit: (ruleId: string, rating: number, comment: string, context?: string) => Promise<boolean>;
};

export type FeedbackDraft = ReturnType<typeof createFeedbackDraft>;

/** A late response only updates the draft from the original popup opening. */
export function createFeedbackDraft(
	rule: string,
	submit: FeedbackConfig['submit'],
	render: (draft: FeedbackDraft) => void,
	initialContext?: string,
) {
	const draft = {
		key: Math.random().toString(),
		initialContext,
		rating: 0,
		status: 'idle' as 'idle' | 'sending' | 'sent' | 'failed',
		get locked() {
			return draft.status === 'sending' || draft.status === 'sent';
		},
		select(rating: number) {
			if (draft.locked) return;
			draft.rating = rating;
			draft.status = 'idle';
			render(draft);
		},
		async send(comment: string, context?: string) {
			if (!draft.rating || draft.locked) return;
			draft.status = 'sending';
			render(draft);
			try {
				draft.status = (await submit(rule, draft.rating, comment, context)) ? 'sent' : 'failed';
			} catch {
				draft.status = 'failed';
			}
			render(draft);
		},
	};
	return draft;
}
