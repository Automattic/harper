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

const warmupRounds = 10;
const sampleRounds = 30;

function median(samples) {
	return samples.sort((a, b) => a - b)[Math.floor(samples.length / 2)];
}

try {
	for (const count of [1, 8, 24]) {
		const inputs = lints.slice(0, count);
		const scalar = {
			hash: () => Promise.all(inputs.map((lint) => linter.contextHash(source, lint))),
			samples: [],
		};
		const batch = {
			hash: () => linter.contextHashes(source, inputs),
			samples: [],
		};
		assert.deepEqual(await batch.hash(), await scalar.hash());

		const scalarFirst = [scalar, batch];
		const batchFirst = [batch, scalar];
		for (let round = 0; round < warmupRounds + sampleRounds; round++) {
			const order = round % 2 === 0 ? scalarFirst : batchFirst;
			for (const { hash, samples } of order) {
				const start = performance.now();
				await hash();
				if (round >= warmupRounds) samples.push(performance.now() - start);
			}
		}

		const scalarMs = median(scalar.samples);
		const batchMs = median(batch.samples);
		console.log(
			`${count} lints: scalar ${scalarMs.toFixed(3)} ms, batch ${batchMs.toFixed(3)} ms (${(scalarMs / batchMs).toFixed(2)}x)`,
		);
	}
} finally {
	for (const lint of lints) lint.free();
	await linter.dispose();
}
