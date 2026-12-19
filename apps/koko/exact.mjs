#!/bin/sh
':' //; if [ -n "$BUN" ]; then exec "$BUN" "$0" "$@"; elif [ -x "$HOME/.bun-1.4.2/bin/bun" ]; then exec "$HOME/.bun-1.4.2/bin/bun" "$0" "$@"; elif command -v bun >/dev/null 2>&1; then exec bun "$0" "$@"; elif [ -x "$HOME/.bun/bin/bun" ]; then exec "$HOME/.bun/bin/bun" "$0" "$@"; else exec bun "$0" "$@"; fi
// koko's launcher: the one JS file in the repo (framework tooling, not app
// code; see docs/framework-pin.md). Exact 3 replaced the old checkout CLI
// (scripts/app-cli.mjs) with the Rust `exact` binary, so this shim maps the
// verbs CI and docs still call onto Exact 3 equivalents and passes every
// other verb straight through:
//
//   contract build [file] --json --errors-only -> exact check [file] [--json]
//     (without --strict, warnings pass and findings fail: errors-only)
//   forma check [.]                            -> exact check
//     (Forma tokens are checked as part of the Contract check)
//   lock                                       -> no-op
//     (the data crate pins exact-data-seam by git rev in Cargo.toml)
//
// Binary discovery: $EXACT_BIN, `exact` on PATH, ~/.cargo/bin/exact, else
// build exact-cli from the $EXACT checkout (CI clones it at the pin).
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

function onPath(name) {
  const found = spawnSync('sh', ['-c', `command -v ${name}`], { encoding: 'utf8' });
  return found.status === 0 ? found.stdout.trim() : null;
}

function exactBinary() {
  if (process.env.EXACT_BIN && existsSync(process.env.EXACT_BIN)) return process.env.EXACT_BIN;
  const fromPath = onPath('exact');
  if (fromPath) return fromPath;
  const cargoBin = join(homedir(), '.cargo', 'bin', 'exact');
  if (existsSync(cargoBin)) return cargoBin;
  const checkout = process.env.EXACT;
  if (checkout && existsSync(join(checkout, 'cli', 'Cargo.toml'))) {
    const build = spawnSync(
      'cargo',
      ['build', '--locked', '--manifest-path', join(checkout, 'Cargo.toml'), '-p', 'exact-cli'],
      { stdio: 'inherit' },
    );
    const built = join(checkout, 'target', 'debug', 'exact');
    if (build.status === 0 && existsSync(built)) return built;
    throw Error(`building exact-cli from ${checkout} failed`);
  }
  throw Error('no exact binary found: install the Exact 3 CLI or set EXACT= to a framework checkout');
}

const args = process.argv.slice(2);
let mapped;
if (args[0] === 'contract' && args[1] === 'build') {
  const rest = args.slice(2).filter((a) => a !== '--errors-only');
  mapped = ['check', ...rest];
} else if (args[0] === 'forma' && args[1] === 'check') {
  const rest = args.slice(2).filter((a) => a === '--json' || a === '--strict');
  mapped = ['check', ...rest];
} else if (args[0] === 'lock') {
  console.log('lock: no-op under Exact 3 (data crate pins exact-data-seam by git rev)');
  process.exit(0);
} else {
  mapped = args;
}

const run = spawnSync(exactBinary(), mapped, { stdio: 'inherit' });
process.exit(run.status ?? 1);
