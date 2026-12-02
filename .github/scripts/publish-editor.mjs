#!/usr/bin/env node
/**
 * Sends a build of the editor to the website.
 *
 *   node .github/scripts/publish-editor.mjs <directory> --url https://example.com --version v3.4.0 [--dry-run]
 *
 * <directory> is what `just build-editor-embed` writes: `editor.js` and the files it loads.
 * The site keeps a build under the version it is given. It starts using the build only once
 * every file has arrived and matches the hash announced for it, so a run that fails partway
 * leaves the site showing the previous build.
 *
 * Needs nothing but Node, so the job that holds a publishing token installs no dependencies.
 */

import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// The WebAssembly binary is tens of megabytes. Sending it in pieces keeps every request far
// below any limit on the size of a request body.
const CHUNK_BYTES = 1024 * 1024;

/**
 * List every file in a build with its size and hash.
 *
 * @param {string} directory The build folder.
 * @returns {Record<string, { bytes: number, sha256: string }>} Keyed by path inside the folder.
 */
export function describe(directory) {
	const files = {};

	for (const file of [...walk(directory)].sort()) {
		const content = readFileSync(path.join(directory, file));

		files[file] = {
			bytes: content.length,
			sha256: createHash('sha256').update(content).digest('hex'),
		};
	}

	if (!('editor.js' in files)) {
		throw new Error(`${directory} has no editor.js. Run "just build-editor-embed" first.`);
	}

	return files;
}

function* walk(directory, prefix = '') {
	for (const entry of readdirSync(path.join(directory, prefix), { withFileTypes: true })) {
		const relative = path.posix.join(prefix, entry.name);

		if (entry.isDirectory()) {
			yield* walk(directory, relative);
		} else if (entry.isFile()) {
			yield relative;
		}
	}
}

/** The audience the site expects in a token, tied to its host name. */
export function audienceFor(siteUrl) {
	return `harper-editor-sync:${new URL(siteUrl).hostname.toLowerCase()}`;
}

/**
 * Ask GitHub for a token that says which repository, tag and workflow this run belongs to.
 * The site checks that instead of a shared secret, so no credential is stored anywhere.
 */
export async function githubToken(audience, env = process.env, fetchImpl = fetch) {
	if (env.HARPER_EDITOR_SYNC_TOKEN) {
		// A locally signed token, for trying a publish against a development site.
		return env.HARPER_EDITOR_SYNC_TOKEN;
	}

	const { ACTIONS_ID_TOKEN_REQUEST_URL: url, ACTIONS_ID_TOKEN_REQUEST_TOKEN: requestToken } = env;

	if (!url || !requestToken) {
		throw new Error(
			'No token available. In GitHub Actions the job needs "permissions: id-token: write".',
		);
	}

	const response = await fetchImpl(`${url}&audience=${encodeURIComponent(audience)}`, {
		headers: { authorization: `bearer ${requestToken}` },
	});

	if (!response.ok) {
		throw new Error(`GitHub did not issue a token (HTTP ${response.status}).`);
	}

	return (await response.json()).value;
}

/**
 * Send a build to the site: the list of files with their hashes, then the files the site
 * lacks, in pieces, then a last call that has the site check the build and switch to it.
 * Publishing the same build twice sends no file the second time.
 *
 * @param {string} directory The build folder.
 * @param {object} options
 * @param {string} options.url The site, such as https://writewithharper.com.
 * @param {string} options.version The release the build belongs to, such as v3.4.0.
 * @param {boolean} [options.dryRun] Report what would be sent and stop.
 * @param {(audience: string) => Promise<string>} [options.token]
 * @param {typeof fetch} [options.fetch]
 * @param {(line: string) => void} [options.log]
 */
export async function publish(directory, options) {
	const {
		url,
		version,
		dryRun = false,
		token = githubToken,
		fetch: fetchImpl = fetch,
		log = console.log,
	} = options;

	const audience = audienceFor(url);
	const manifest = { version, files: describe(directory) };

	async function call(step, query, body, contentType) {
		// rest_route works whether or not the site has pretty permalinks.
		const address = new URL(`/?rest_route=/harper-editor/v1/${step}`, url);

		for (const [name, value] of Object.entries(query)) {
			address.searchParams.set(name, String(value));
		}

		const response = await fetchImpl(address, {
			method: 'POST',
			headers: {
				'content-type': contentType,
				authorization: `Bearer ${await token(audience)}`,
			},
			body,
		});

		const text = await response.text();
		let data;

		try {
			data = JSON.parse(text);
		} catch {
			throw new Error(`${step}: the site answered HTTP ${response.status} without JSON.`);
		}

		if (!response.ok) {
			throw new Error(`${step}: ${data.message ?? `HTTP ${response.status}`}`);
		}

		return data;
	}

	const json = (step) => call(step, {}, JSON.stringify(manifest), 'application/json');
	const plan = await json('plan');

	log(`${version}: ${plan.needed.length} of ${Object.keys(manifest.files).length} files to send.`);

	if (dryRun) {
		log('Dry run: nothing was changed.');
		return plan;
	}

	for (const file of plan.needed) {
		const content = readFileSync(path.join(directory, file));
		const count = Math.max(1, Math.ceil(content.length / CHUNK_BYTES));

		log(`  send  ${file} (${content.length} bytes)`);

		for (let index = 0; index < count; index++) {
			await call(
				'chunk',
				{ version, path: file, index, count },
				content.subarray(index * CHUNK_BYTES, (index + 1) * CHUNK_BYTES),
				'application/octet-stream',
			);
		}
	}

	const finished = await json('finish');

	log(`Done: the site now shows the editor from ${finished.version}.`);

	return { ...plan, ...finished };
}

async function main(argv) {
	const [directory, ...flags] = argv;
	const flag = (name) => (flags.includes(name) ? flags[flags.indexOf(name) + 1] : undefined);
	const url = flag('--url');
	const version = flag('--version');

	if (directory && url && version && statSync(directory).isDirectory()) {
		await publish(directory, { url, version, dryRun: flags.includes('--dry-run') });
		return;
	}

	console.error(
		'Usage: publish-editor.mjs <directory> --url <site> --version <release> [--dry-run]',
	);
	process.exitCode = 2;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => {
		console.error(`::error::${error.message}`);
		process.exitCode = 1;
	});
}
