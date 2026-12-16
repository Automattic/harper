import type { InferenceProvider } from './types.ts';

/**
 * Answer requests through an HTTP endpoint that keeps the model's key to itself.
 *
 * The endpoint takes an `InferenceRequest` as JSON in a `POST`, and answers `{ answer }`
 * with the model's parsed JSON. When it cannot, it answers with an error status and
 * `{ error }`, a sentence that can be shown to the author.
 *
 * Whoever hosts the studio provides the endpoint. `pnpm dev` serves one that runs the
 * Claude Code CLI (`scripts/dev-inference.ts`).
 */
export function endpointProvider(url: string, signal?: AbortSignal): InferenceProvider {
	return async (request) => {
		const response = await fetch(url, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: JSON.stringify(request),
			signal,
		});

		const body: unknown = await response.json().catch(() => undefined);
		const fields =
			typeof body === 'object' && body !== null ? (body as Record<string, unknown>) : {};

		if (!response.ok) {
			const reason =
				typeof fields.error === 'string' ? fields.error : `It answered ${response.status}.`;
			throw new Error(`The language model could not be reached. ${reason}`);
		}

		return fields.answer;
	};
}
