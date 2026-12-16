import type { IncomingMessage } from 'node:http';
import type { Plugin } from 'vite';
import type { InferenceRequest } from '../src/generate/types.ts';
import { claudeCliProvider, recordedProvider } from './providers.ts';

/** Where the dev server answers the studio's requests to a language model. */
export const DEV_INFERENCE_PATH = '/api/inference';

/** More than any request the studio makes, and far less than would trouble the machine. */
const MAX_BODY_LENGTH = 200_000;

function readBody(request: IncomingMessage): Promise<string> {
	return new Promise((resolve, reject) => {
		let body = '';

		request.setEncoding('utf8');
		request.on('data', (chunk: string) => {
			body += chunk;

			if (body.length > MAX_BODY_LENGTH) {
				reject(new Error('The request is too long.'));
				request.destroy();
			}
		});
		request.on('end', () => resolve(body));
		request.on('error', reject);
	});
}

function isInferenceRequest(value: unknown): value is InferenceRequest {
	if (typeof value !== 'object' || value === null) {
		return false;
	}

	const { system, prompt, schema, maxOutputTokens } = value as Record<string, unknown>;

	return (
		typeof system === 'string' &&
		typeof prompt === 'string' &&
		typeof schema === 'object' &&
		schema !== null &&
		typeof maxOutputTokens === 'number'
	);
}

/**
 * Lets `pnpm dev` stand in for the website's inference endpoint.
 *
 * It answers with the Claude Code CLI, using whatever account the CLI is signed in to on
 * this machine, so no key is needed and none reaches the browser. Set `WEIRPACK_MODEL` to
 * choose the model. Set `WEIRPACK_RECORDINGS` to a folder to save every answer there and
 * reuse it, which makes a run repeatable and free.
 *
 * A build does not include this.
 */
export function devInference(): Plugin {
	return {
		name: 'weir-studio-dev-inference',
		apply: 'serve',
		configureServer(server) {
			const cli = claudeCliProvider(process.env.WEIRPACK_MODEL ?? 'claude-opus-5-5');
			const recordings = process.env.WEIRPACK_RECORDINGS;
			const provider = recordings ? recordedProvider(recordings, cli).provider : cli;

			server.middlewares.use(DEV_INFERENCE_PATH, async (request, response) => {
				const answer = (status: number, body: unknown) => {
					response.statusCode = status;
					response.setHeader('Content-Type', 'application/json');
					response.end(JSON.stringify(body));
				};

				// Only the studio's own page may spend the CLI account's usage.
				const origin = request.headers.origin;
				if (origin && new URL(origin).host !== request.headers.host) {
					answer(403, { error: 'This endpoint only answers the page it serves.' });
					return;
				}
				if (request.method !== 'POST') {
					answer(405, { error: 'Send a POST.' });
					return;
				}

				try {
					const body: unknown = JSON.parse(await readBody(request));

					if (!isInferenceRequest(body)) {
						answer(400, { error: 'The request is not an inference request.' });
						return;
					}

					answer(200, { answer: await provider(body) });
				} catch (error) {
					answer(502, { error: error instanceof Error ? error.message : String(error) });
				}
			});
		},
	};
}
