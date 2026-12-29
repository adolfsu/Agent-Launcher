import { homedir } from 'node:os';
import { resolve } from 'node:path';
import cli from '@tauri-apps/cli';

// Cargo dependencies can embed absolute source paths in panic messages.
// Use Cargo's separator so that paths containing spaces stay a single argument.
const flags = process.env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f')
  ?? (process.env.RUSTFLAGS ?? '').split(' ').filter(Boolean);
flags.push(
  `--remap-path-prefix=${homedir()}=/build/user`,
  `--remap-path-prefix=${resolve('.')}=/build/agent-launcher`,
);
process.env.CARGO_ENCODED_RUSTFLAGS = flags.join('\x1f');
await cli.run(['build', '--no-bundle', '--', '--locked'], 'tauri');
