import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { InferenceProvider, InferenceRequest } from '../src/generate/types.ts';

/**
 * Answer requests with the Claude Code CLI, using whatever account it is signed in to.
 *
 * This is for trying the generator on your own machine. The website will send the same
 * requests to its own endpoint instead.
 */
export function claudeCliProvider(model: string): InferenceProvider {
	return (request) =>
		new Promise((resolve, reject) => {
			const child = spawn(
				'claude',
				[
					'-p',
					'--model',
					model,
					'--tools',
					'',
					'--system-prompt',
					request.system,
					'--json-schema',
					JSON.stringify(request.schema),
					'--output-format',
					'json',
				],
				// A directory of no project, so that no project's instructions reach the model.
				{ cwd: tmpdir(), stdio: ['pipe', 'pipe', 'inherit'] },
			);

			let stdout = '';
			child.stdout.on('data', (data) => {
				stdout += data;
			});
			child.on('error', reject);
			child.on('close', () => {
				try {
					const output = JSON.parse(stdout);

					// The CLI reports some failures, such as not being signed in, as a result.
					if (output.is_error || output.structured_output === undefined) {
						reject(new Error(`Claude gave no structured answer: ${output.result}`));
					} else {
						resolve(output.structured_output);
					}
				} catch {
					reject(new Error(`Claude printed something other than JSON: ${stdout.slice(0, 500)}`));
				}
			});

			child.stdin.end(request.prompt);
		});
}

export type RecordedProvider = {
	provider: InferenceProvider;
	/** The request files that still have no answer beside them. */
	pending: string[];
};

/**
 * Answer requests from a folder of saved answers, and save what is missing.
 *
 * Each request is stored as `<hash>.request.json`, and its answer is read from
 * `<hash>.response.json`. A request with no saved answer goes to `fallback` if there is
 * one, and its answer is saved. Otherwise it is listed as pending and gets an empty answer,
 * so that one run writes every request there is to answer.
 *
 * This makes a run repeatable without a model, and lets anything answer the requests: a
 * person, another tool, or a model that is being compared with the last one.
 */
export function recordedProvider(folder: string, fallback?: InferenceProvider): RecordedProvider {
	mkdirSync(folder, { recursive: true });
	const pending: string[] = [];

	const provider = async (request: InferenceRequest): Promise<unknown> => {
		const hash = createHash('sha256').update(JSON.stringify(request)).digest('hex').slice(0, 16);
		const requestFile = join(folder, `${hash}.request.json`);
		const responseFile = join(folder, `${hash}.response.json`);

		if (existsSync(responseFile)) {
			return JSON.parse(readFileSync(responseFile, 'utf8'));
		}

		writeFileSync(requestFile, JSON.stringify(request, null, '\t'));

		if (!fallback) {
			pending.push(requestFile);
			return {};
		}

		const answer = await fallback(request);
		writeFileSync(responseFile, JSON.stringify(answer, null, '\t'));
		return answer;
	};

	return { provider, pending };
}
