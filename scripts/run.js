'use strict';
// Runs Cargo for "npm run dev / dist / test". No npm packages are used.
const { spawnSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const root = path.join(__dirname, '..');
const win = process.platform === 'win32';
const local = path.join(os.homedir(), '.cargo', 'bin', win ? 'cargo.exe' : 'cargo');
const cargo = fs.existsSync(local) ? local : 'cargo';

const mode = process.argv[2];
const args = { dev: ['run'], dist: ['build', '--release'], test: ['test'] }[mode];
if (!args) throw new Error('Use: npm run dev | dist | test');

// Keep your user name and folder paths out of the finished exe, and harden Windows builds.
const flags = [`--remap-path-prefix=${os.homedir()}=~`, `--remap-path-prefix=${root}=.`];
if (win) flags.push('-Ctarget-feature=+crt-static', '-Ccontrol-flow-guard=yes');
const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') };

const run = spawnSync(cargo, [...args, '--locked'], { cwd: root, stdio: 'inherit', env });
if (run.error) {
  console.error('\nRust is needed once to build the app (Node alone cannot compile Rust).');
  console.error('Install it from https://rustup.rs' + (win ? ' and accept the Visual Studio C++ Build Tools it offers.' : '.'));
  console.error('Then open a new terminal and run this command again.\n');
  process.exit(1);
}
if (run.status !== 0) process.exit(run.status || 1);

if (mode === 'dist') {
  const target = process.env.CARGO_TARGET_DIR || path.join(root, 'target');
  const out = path.join(root, 'dist');
  const name = win ? 'Squeeze Textures.exe' : 'Squeeze Textures';
  fs.mkdirSync(out, { recursive: true });
  fs.copyFileSync(path.join(target, 'release', win ? 'squeeze-textures.exe' : 'squeeze-textures'), path.join(out, name));
  console.log('\nBuilt ' + path.join(out, name));
}
