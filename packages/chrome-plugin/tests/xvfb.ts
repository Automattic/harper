import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';

export type XvfbEnvironment = { DISPLAY: string; XAUTHORITY: string };

/** Own a private X display for a Playwright worker, outside its browser process groups. */
export async function withXvfb(use: (env: XvfbEnvironment) => Promise<void>) {
	// Keep the supervisor outside the worker's process group so it can clean up after Ctrl+C.
	// EOF on the worker's pipe ends the command, so xvfb-run performs its normal cleanup.
	const supervisor = spawn(
		'xvfb-run',
		[
			'--auto-servernum',
			'--error-file=/dev/stderr',
			'sh',
			'-c',
			'printf "%s\t%s\n" "$DISPLAY" "$XAUTHORITY"; exec cat >/dev/null',
		],
		{ stdio: ['pipe', 'pipe', 'inherit'], detached: true },
	);
	const exited = once(supervisor, 'close');
	const output = createInterface({ input: supervisor.stdout });
	try {
		const line = await Promise.race([
			once(output, 'line').then(([line]) => String(line)),
			exited.then(([code, signal]) => {
				throw new Error(`xvfb-run exited before its display was ready: ${signal ?? code}`);
			}),
		]);
		const [DISPLAY, XAUTHORITY] = line.split('\t');
		if (!/^:\d+$/.test(DISPLAY) || !XAUTHORITY)
			throw new Error('Invalid xvfb-run display handshake');
		await use({ DISPLAY, XAUTHORITY });
	} finally {
		output.close();
		supervisor.stdin.end();
		await exited;
	}
	const [code, signal] = await exited;
	if (code !== 0) throw new Error(`xvfb-run exited with ${signal ?? code}`);
}
