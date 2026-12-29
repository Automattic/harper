import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

export type XvfbEnvironment = { DISPLAY: string; XAUTHORITY: string };

/** Own a private X display for a Playwright worker, outside its browser process groups. */
export async function withXvfb(use: (env: XvfbEnvironment) => Promise<void>) {
	const script = fileURLToPath(new URL('./xvfb-supervisor.mjs', import.meta.url));
	const supervisor = spawn(process.execPath, [script], {
		stdio: ['pipe', 'pipe', 'inherit'],
		detached: true,
	});
	const exited = once(supervisor, 'close');
	const output = createInterface({ input: supervisor.stdout });
	const ready = Promise.race([
		once(output, 'line').then(([line]) => String(line)),
		exited.then(([code, signal]) => {
			throw new Error(`Xvfb supervisor exited before its display was ready: ${signal ?? code}`);
		}),
	]);
	try {
		const [DISPLAY, XAUTHORITY] = (await ready).split('\t');
		if (!/^:\d+$/.test(DISPLAY) || !XAUTHORITY) throw new Error('Invalid Xvfb display handshake');
		await use({ DISPLAY, XAUTHORITY });
	} finally {
		output.close();
		supervisor.stdin.end();
		await exited;
	}
	const [code, signal] = await exited;
	if (code !== 0) throw new Error(`Xvfb supervisor exited with ${signal ?? code}`);
}
