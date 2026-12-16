// Generate a Weirpack from a sample of writing, without the Studio interface.
//
//   node scripts/generate-weirpack.ts chapter.md --out chapter.weirpack
//
// Build `harper.js` first (`just build-harperjs`). See `--help` for the options.

import { readFileSync, writeFileSync } from 'node:fs';
import { basename, extname } from 'node:path';
import { parseArgs } from 'node:util';
import { LocalLinter, packWeirpackFiles } from 'harper.js';
import { binary } from 'harper.js/binary';
import { generateWeirpack } from '../src/generate/generate.ts';
import { claudeCliProvider, recordedProvider } from './providers.ts';

const HELP = `Usage: node scripts/generate-weirpack.ts <source file> [options]

  --out <file>         Where to write the pack. Default: <source name>.weirpack
  --model <name>       The model the Claude CLI should use. Default: claude-opus-5-5
  --recordings <dir>   Read the model's answers from this folder, and save new ones to it.
  --offline            With --recordings: never call a model. Requests with no saved
                       answer are written to the folder for something else to answer.
  --author <name>      The author to put in the pack's manifest. Default: Anonymous
  --license <name>     The license to put in the pack's manifest. Default: UNLICENSED
`;

const { values, positionals } = parseArgs({
	allowPositionals: true,
	options: {
		out: { type: 'string' },
		model: { type: 'string', default: 'claude-opus-5-5' },
		recordings: { type: 'string' },
		offline: { type: 'boolean', default: false },
		author: { type: 'string', default: 'Anonymous' },
		license: { type: 'string', default: 'UNLICENSED' },
		help: { type: 'boolean', default: false },
	},
});

const sourceFile = positionals[0];

if (values.help || !sourceFile) {
	console.log(HELP);
	process.exit(values.help ? 0 : 1);
}
if (values.offline && !values.recordings) {
	console.error('--offline needs --recordings, or there is nothing to answer with.');
	process.exit(1);
}

const name = basename(sourceFile, extname(sourceFile));
const out = values.out ?? `${name}.weirpack`;

const claude = claudeCliProvider(values.model);
const recorded = values.recordings
	? recordedProvider(values.recordings, values.offline ? undefined : claude)
	: undefined;

const { files, report } = await generateWeirpack({
	source: readFileSync(sourceFile, 'utf8'),
	provider: recorded?.provider ?? claude,
	createLinter: (dialect) => new LocalLinter({ binary, dialect }),
	manifest: {
		name,
		author: values.author,
		version: '0.1.0',
		description: `Names, terms and conventions found in ${basename(sourceFile)}.`,
		license: values.license,
	},
	lintOptions: { language: extname(sourceFile) === '.md' ? 'markdown' : 'plaintext' },
	onProgress: (message) => console.error(message),
});

if (recorded?.pending.length) {
	console.error(`\n${recorded.pending.length} request(s) have no saved answer yet:`);
	for (const file of recorded.pending) {
		console.error(`  ${file}`);
	}
	console.error('Save each answer beside its request as <hash>.response.json and run again.');
	process.exit(2);
}

writeFileSync(out, packWeirpackFiles(files));
writeFileSync(`${out}.report.json`, JSON.stringify(report, null, '\t'));

const { findings, rejected } = report;

console.log(`
Wrote ${out}

Dialect:           ${report.dialect}
Unknown words:     ${report.unknownWords}
  kept as terms:   ${findings.terms.length}
  taken for typos: ${findings.typos.length}
Preferences found: ${findings.preferences.length}
  rules kept:      ${report.rules.length}
  rules rejected:  ${rejected.length}
Harper's lints on the source, without the pack: ${report.lintsBefore.total} (${report.lintsBefore.spelling} spelling)
Harper's lints on the source, with the pack:    ${report.lintsAfter.total} (${report.lintsAfter.spelling} spelling)`);

for (const { name: rule, reason, detail } of rejected) {
	console.log(`\nRejected ${rule} (${reason}): ${detail}`);
}
