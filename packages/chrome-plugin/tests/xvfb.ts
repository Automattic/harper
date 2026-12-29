import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { constants, open } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

export type XvfbEnvironment = { DISPLAY: string; XAUTHORITY: string };

/** Own a private X display for a Playwright worker, outside its browser process groups. */
export async function withXvfb(use: (env: XvfbEnvironment) => Promise<void>) {
	// Keep the supervisor outside the worker's process group so it can clean up after Ctrl+C.
	// EOF on the worker's pipe ends the command, so xvfb-run performs its normal cleanup.
	const lock = await open(
		join(tmpdir(), `harper-xvfb-${process.getuid?.()}.lock`),
		constants.O_CREAT | constants.O_NOFOLLOW | constants.O_WRONLY,
		0o600,
	);
	const supervisor = spawn(
		'sh',
		[
			'-ec',
			'flock 3; exec "$@"',
			'sh',
			'xvfb-run',
			'--auto-servernum',
			'sh',
			'-ec',
			'flock -u 3; exec 3>&-; printf "%s\t%s\n" "$DISPLAY" "$XAUTHORITY"; exec cat >/dev/null',
		],
		{ stdio: ['pipe', 'pipe', 'inherit', lock.fd], detached: true },
	);
	const exited = once(supervisor, 'close');
	const output = createInterface({ input: supervisor.stdout! });
	const ready = Promise.race([
		once(output, 'line').then(([line]) => String(line)),
		exited.then(([code, signal]) => {
			throw new Error(`xvfb-run exited before its display was ready: ${signal ?? code}`);
		}),
	]);
	try {
		const [line] = await Promise.all([ready, lock.close()]);
		const [DISPLAY, XAUTHORITY] = line.split('\t');
		if (!/^:\d+$/.test(DISPLAY) || !XAUTHORITY)
			throw new Error('Invalid xvfb-run display handshake');
		await use({ DISPLAY, XAUTHORITY });
	} finally {
		output.close();
		supervisor.stdin!.end();
		await exited;
	}
	const [code, signal] = await exited;
	if (code !== 0) throw new Error(`xvfb-run exited with ${signal ?? code}`);
}
