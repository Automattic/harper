// After just build-harperjs, run node packages/harper.js/benchmarks/context-hashes.mjs.
// Measures LocalLinter hashing with prepared lints, excluding Worker transport.
import assert from 'node:assert/strict';
import { performance } from 'node:perf_hooks';
import { LocalLinter } from 'harper.js';
import { binaryInlined } from 'harper.js/binaryInlined';

const linter = new LocalLinter({ binary: binaryInlined });
const source = 'The cofee order has the wrong adress and needs to be updated. '.repeat(12).trim();
const lints = await linter.lint(source, { language: 'plaintext' });
assert.ok(lints.length >= 24);

function median(samples) {
	return samples.sort((a, b) => a - b)[Math.floor(samples.length / 2)];
}

try {
	for (const count of [1, 8, 24]) {
		const inputs = lints.slice(0, count);
		const scalar = () => Promise.all(inputs.map((lint) => linter.contextHash(source, lint)));
		const batch = () => linter.contextHashes(source, inputs);
		assert.deepEqual(await batch(), await scalar());

		const samples = { scalar: [], batch: [] };
		for (let i = 0; i < 40; i++) {
			const order = i % 2 === 0 ? ['scalar', 'batch'] : ['batch', 'scalar'];
			for (const mode of order) {
				const start = performance.now();
				await (mode === 'scalar' ? scalar() : batch());
				if (i >= 10) samples[mode].push(performance.now() - start);
			}
		}

		const scalarMs = median(samples.scalar);
		const batchMs = median(samples.batch);
		console.log(
			`${count} lints: scalar ${scalarMs.toFixed(3)} ms, batch ${batchMs.toFixed(3)} ms (${(scalarMs / batchMs).toFixed(2)}x)`,
		);
	}
} finally {
	for (const lint of lints) lint.free();
	await linter.dispose();
}
