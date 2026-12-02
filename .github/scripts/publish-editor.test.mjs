import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { audienceFor, describe, githubToken, publish } from './publish-editor.mjs';

const MEGABYTE = 1024 * 1024;

/** A throwaway build folder holding the given files. */
function build(files) {
	const root = mkdtempSync(path.join(tmpdir(), 'publish-editor-'));

	for (const [file, contents] of Object.entries(files)) {
		mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
		writeFileSync(path.join(root, file), contents);
	}

	return root;
}

/** A site that asks for the given files and records every request made of it. */
function site(needed) {
	const requests = [];

	const fetchImpl = async (address, init) => {
		const url = new URL(address);
		const step = url.searchParams.get('rest_route').split('/').pop();

		requests.push({ step, url, init });

		const answers = { plan: { needed }, chunk: {}, finish: { version: 'v3.4.0' } };

		return new Response(JSON.stringify(answers[step]), { status: 200 });
	};

	return { requests, fetch: fetchImpl };
}

const options = (extra) => ({
	url: 'https://example.com',
	version: 'v3.4.0',
	token: async () => 'a-token',
	log: () => {},
	...extra,
});

test('a build is described by the size and hash of each of its files', () => {
	const root = build({ 'editor.js': 'export {};', 'assets/engine.wasm': Buffer.alloc(10, 1) });

	assert.deepEqual(describe(root), {
		'assets/engine.wasm': {
			bytes: 10,
			sha256: createHash('sha256').update(Buffer.alloc(10, 1)).digest('hex'),
		},
		'editor.js': {
			bytes: 10,
			sha256: createHash('sha256').update('export {};').digest('hex'),
		},
	});
});

test('a folder without editor.js is not a build', () => {
	assert.throws(() => describe(build({ 'notes.txt': 'nothing' })), /no editor\.js/);
});

test('the audience names the site, so a token for one site is useless on another', () => {
	assert.equal(
		audienceFor('https://WriteWithHarper.com/'),
		'harper-editor-sync:writewithharper.com',
	);
});

test('publish sends every hash, then only the files the site lacks, then finishes', async () => {
	const root = build({ 'editor.js': 'export {};', 'assets/style.css': 'a{}' });
	const { requests, fetch } = site(['editor.js']);

	await publish(root, options({ fetch }));

	assert.deepEqual(
		requests.map(({ step }) => step),
		['plan', 'chunk', 'finish'],
	);

	const [plan, chunk] = requests;

	assert.deepEqual(JSON.parse(plan.init.body), { version: 'v3.4.0', files: describe(root) });
	assert.equal(plan.init.headers.authorization, 'Bearer a-token');
	assert.equal(chunk.url.searchParams.get('version'), 'v3.4.0');
	assert.equal(chunk.url.searchParams.get('path'), 'editor.js');
	assert.equal(chunk.url.searchParams.get('index'), '0');
	assert.equal(chunk.url.searchParams.get('count'), '1');
	assert.equal(chunk.init.headers['content-type'], 'application/octet-stream');
	assert.equal(Buffer.from(chunk.init.body).toString(), 'export {};');
});

test('a large file is sent in pieces that add up to the file', async () => {
	const engine = Buffer.concat([
		Buffer.alloc(MEGABYTE, 1),
		Buffer.alloc(MEGABYTE, 2),
		Buffer.alloc(5, 3),
	]);
	const root = build({ 'editor.js': 'export {};', 'assets/engine.wasm': engine });
	const { requests, fetch } = site(['assets/engine.wasm']);

	await publish(root, options({ fetch }));

	const chunks = requests.filter(({ step }) => step === 'chunk');

	assert.deepEqual(
		chunks.map(({ url }) => [url.searchParams.get('index'), url.searchParams.get('count')]),
		[
			['0', '3'],
			['1', '3'],
			['2', '3'],
		],
	);
	assert.ok(Buffer.concat(chunks.map(({ init }) => Buffer.from(init.body))).equals(engine));
});

test('when the site has every file, none is uploaded', async () => {
	const { requests, fetch } = site([]);

	await publish(build({ 'editor.js': 'export {};' }), options({ fetch }));

	assert.deepEqual(
		requests.map(({ step }) => step),
		['plan', 'finish'],
	);
});

test('a dry run asks what would be sent and sends nothing else', async () => {
	const { requests, fetch } = site(['editor.js']);

	await publish(build({ 'editor.js': 'export {};' }), options({ fetch, dryRun: true }));

	assert.deepEqual(
		requests.map(({ step }) => step),
		['plan'],
	);
});

test('a refusal from the site fails the run with its message', async () => {
	const fetch = async () =>
		new Response(JSON.stringify({ message: 'This release is not allowed to publish.' }), {
			status: 403,
		});

	await assert.rejects(
		publish(build({ 'editor.js': 'export {};' }), options({ fetch })),
		/plan: This release is not allowed to publish\./,
	);
});

test('in GitHub Actions the token comes from the run, with the site as its audience', async () => {
	const asked = [];
	const fetch = async (address, init) => {
		asked.push({ address, init });

		return new Response(JSON.stringify({ value: 'issued' }), { status: 200 });
	};
	const env = {
		ACTIONS_ID_TOKEN_REQUEST_URL: 'https://github.example/token?api-version=2',
		ACTIONS_ID_TOKEN_REQUEST_TOKEN: 'request-token',
	};

	assert.equal(await githubToken('harper-editor-sync:example.com', env, fetch), 'issued');
	assert.equal(
		asked[0].address,
		'https://github.example/token?api-version=2&audience=harper-editor-sync%3Aexample.com',
	);
	assert.equal(asked[0].init.headers.authorization, 'bearer request-token');
	await assert.rejects(githubToken('harper-editor-sync:example.com', {}, fetch), /id-token: write/);
});
