import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Readable } from 'node:stream';
import { text } from 'node:stream/consumers';
import { pipeline } from 'node:stream/promises';

async function writeAuthority(file, display, cookie) {
	await writeFile(file, '', { mode: 0o600 });
	const xauth = spawn('xauth', ['-f', file, 'source', '-'], {
		stdio: ['pipe', 'ignore', 'inherit'],
	});
	const [[code, signal]] = await Promise.all([
		once(xauth, 'close'),
		pipeline(Readable.from([`add :${display} MIT-MAGIC-COOKIE-1 ${cookie}\n`]), xauth.stdin),
	]);
	if (code !== 0) throw new Error(`xauth exited with ${signal ?? code}`);
}

async function readDisplayNumber(input, failed) {
	const display = (await text(input)).trim();
	if (!display) return failed;
	if (!/^\d+$/.test(display)) throw new Error(`Invalid Xvfb display number: ${display}`);
	return display;
}

async function serveDisplay(directory, signal) {
	const cookie = randomBytes(16).toString('hex');
	const serverAuthority = join(directory, 'server.auth');
	const clientAuthority = join(directory, 'client.auth');
	await writeAuthority(serverAuthority, 0, cookie);
	signal.throwIfAborted();
	const workerClosed = once(signal, 'abort').then(() => undefined);

	const xvfb = spawn(
		'Xvfb',
		['-displayfd', '3', '-nolisten', 'tcp', '-auth', serverAuthority, '-screen', '0', '640x480x24'],
		{ stdio: ['ignore', 'ignore', 'pipe', 'pipe'] },
	);
	const exited = once(xvfb, 'close');
	const failed = Promise.all([exited, text(xvfb.stderr)]).then(([[code, signal], stderr]) => {
		const details = stderr.trim();
		throw new Error(
			`Xvfb exited unexpectedly with ${signal ?? code}${details ? `\n${details}` : ''}`,
		);
	});
	try {
		const display = await Promise.race([
			readDisplayNumber(xvfb.stdio[3], failed),
			workerClosed,
			failed,
		]);
		if (display === undefined) return;

		await writeAuthority(clientAuthority, display, cookie);
		await pipeline(Readable.from([`:${display}\t${clientAuthority}\n`]), process.stdout, {
			signal,
		});
		await Promise.race([workerClosed, failed]);
	} finally {
		xvfb.kill();
		await exited;
	}
}

const worker = new AbortController();
process.stdin.once('end', () => worker.abort());
process.stdin.resume();
const directory = await mkdtemp(join(tmpdir(), 'harper-xvfb-'));
try {
	await serveDisplay(directory, worker.signal);
} catch (error) {
	if (!worker.signal.aborted || error.name !== 'AbortError') throw error;
} finally {
	await rm(directory, { recursive: true, force: true });
}
