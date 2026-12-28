// Builds @jafari/maps: three wasm files from Rust, then TypeScript.
//   node scripts/build.mjs [--ts-only]
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliCompressSync, gzipSync } from 'node:zlib';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const repo = resolve(pkg, '../..');
const target = join(repo, 'target/wasm-sdk');
const out = join(pkg, 'dist/wasm');
const env = { ...process.env, PATH: `${join(homedir(), '.cargo/bin')}:${process.env.PATH}` };
const run = (cmd, args, more = {}) => execFileSync(cmd, args, { stdio: 'inherit', cwd: repo, env: { ...env, ...more } });

// wasm-bindgen must match the crate exactly.
const VERSION = '0.2.130';
const SHA256 = { 'x86_64-unknown-linux-musl': '9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f' };

async function bindgen() {
  const dir = join(repo, 'target/tools', `wasm-bindgen-${VERSION}`);
  const exe = join(dir, 'bin/wasm-bindgen');
  if (existsSync(exe)) return exe;
  mkdirSync(join(dir, 'bin'), { recursive: true });
  const triple = process.platform === 'linux' && process.arch === 'x64' ? 'x86_64-unknown-linux-musl' : null;
  if (!triple) {
    run('cargo', ['install', 'wasm-bindgen-cli', '--version', VERSION, '--locked', '--root', dir]);
    return exe;
  }
  const name = `wasm-bindgen-${VERSION}-${triple}`;
  const res = await fetch(`https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${VERSION}/${name}.tar.gz`);
  if (!res.ok) throw new Error(`cannot download wasm-bindgen: HTTP ${res.status}`);
  const data = Buffer.from(await res.arrayBuffer());
  const hash = createHash('sha256').update(data).digest('hex');
  if (hash !== SHA256[triple]) throw new Error(`wasm-bindgen: unexpected checksum ${hash}`);
  const tmp = join(tmpdir(), `${name}-${process.pid}`);
  mkdirSync(tmp, { recursive: true });
  writeFileSync(join(tmp, 'a.tgz'), data);
  execFileSync('tar', ['xzf', join(tmp, 'a.tgz'), '-C', dir, '--strip-components=1', `${name}/wasm-bindgen`]);
  renameSync(join(dir, 'wasm-bindgen'), exe);
  chmodSync(exe, 0o755);
  rmSync(tmp, { recursive: true, force: true });
  return exe;
}

// What rustc emits for this target; --all-features would use proposals that browsers do not have.
const FEATURES = ['bulk-memory', 'mutable-globals', 'sign-ext', 'nontrapping-float-to-int', 'reference-types', 'multivalue'].map((f) => `--enable-${f}`);

function optimizer() {
  const file = createRequire(import.meta.url).resolve('binaryen');
  return join(dirname(file), 'bin/wasm-opt');
}

async function wasm() {
  const tool = await bindgen();
  const opt = optimizer();
  mkdirSync(out, { recursive: true });
  for (const [feature, name] of [['worker', 'prepare'], ['webgpu', 'webgpu'], ['webgl', 'webgl']]) {
    run('cargo', ['build', '--release', '-p', 'mapengine-wasm', '--features', feature, '--target', 'wasm32-unknown-unknown', '--target-dir', target], {
      CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '2',
      CARGO_PROFILE_RELEASE_OPT_LEVEL: feature === 'worker' ? '3' : 's',
      CARGO_PROFILE_RELEASE_LTO: 'fat',
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '1',
      CARGO_PROFILE_RELEASE_PANIC: 'abort',
      CARGO_PROFILE_RELEASE_STRIP: 'debuginfo',
    });
    const built = join(target, 'wasm32-unknown-unknown/release/mapengine_wasm.wasm');
    run(tool, [built, '--target', 'web', '--out-dir', out, '--out-name', name, '--omit-default-module-path', '--remove-name-section', '--remove-producers-section']);
    const file = join(out, `${name}_bg.wasm`);
    run(process.execPath, [opt, file, '-o', file, feature === 'worker' ? '-O3' : '-Os', ...FEATURES]);
    const data = readFileSync(file);
    const kb = (n) => `${(n / 1000).toFixed(0)} KB`;
    console.log(`${name}: ${kb(statSync(file).size)}, gzip ${kb(gzipSync(data, { level: 9 }).length)}, brotli ${kb(brotliCompressSync(data).length)}`);
  }
}

if (!process.argv.includes('--ts-only')) await wasm();
cpSync(join(pkg, 'assets'), join(pkg, 'dist/worlds'), { recursive: true });
const tsc = join(dirname(createRequire(import.meta.url).resolve('typescript/package.json')), 'bin/tsc');
execFileSync(process.execPath, [tsc, '-p', pkg], { stdio: 'inherit', cwd: pkg });
