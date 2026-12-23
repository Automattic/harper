import type { SubmitSuggestionFeedbackRequest } from '../protocol';

const endpoint = 'https://writewithharper.com/api/suggestion-feedback';

/** Fingerprint the original archive bytes, not its filename or Base64 representation. */
async function hashWeirpack(bytes: BufferSource): Promise<string> {
	const digest = await crypto.subtle.digest('SHA-256', bytes);
	return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** Send only the rule, rating, optional comment, build commit, and sorted pack fingerprints. */
export async function postSuggestionFeedback(
	{ ruleId, rating, comment }: SubmitSuggestionFeedbackRequest,
	commit: string,
	weirpacks: BufferSource[],
): Promise<boolean> {
	const hashes = await Promise.all(weirpacks.map(hashWeirpack));
	const body = new FormData();
	body.set('rule_id', ruleId);
	body.set('rating', String(rating));
	const trimmedComment = comment.trim();
	if (trimmedComment) body.set('comment', trimmedComment);
	body.set('commit_hash', commit);
	body.set('weirpack_hashes', JSON.stringify(hashes.sort()));

	const response = await fetch(endpoint, {
		method: 'POST',
		body,
		credentials: 'omit',
		redirect: 'error',
	});
	return response.ok;
}
