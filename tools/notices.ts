import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const document = 'THIRD-PARTY-NOTICES.md';
const heading = '## Cargo dependencies\n';
const separator = '='.repeat(74);
const upstream = 'Upstream: ';
const runeNotices = [
  'LICENSE',
  'THIRD_PARTY_NOTICES.md',
  'crates/rune-svg/LICENSE-BSD-3-CLAUSE',
  'crates/rune-win32/LICENSE-MIT',
  'crates/rune-a11y/THIRD_PARTY_NOTICES.md',
  'crates/rune-text-fonts/assets/Inter-LICENSE.txt',
  'crates/rune-text-fonts/assets/IBMPlexMono-LICENSE.txt',
  'crates/rune-kit-core/assets/math/FONT_NOTICE.txt',
  'crates/rune-kit-core/assets/math/OFL.txt',
];

type CargoPackage = {
  id: string;
  name: string;
  version: string;
  source: string | null;
  manifest_path: string;
  license: string | null;
  license_file: string | null;
};

function compare(a: string, b: string) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function dependencies() {
  const packages = new Map<string, CargoPackage>();
  for (const target of ['x86_64-pc-windows-msvc', 'aarch64-apple-darwin']) {
    const data = execFileSync(
      'cargo',
      ['metadata', '--locked', '--format-version', '1', '--filter-platform', target],
      { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 },
    );
    const metadata: { packages: CargoPackage[] } = JSON.parse(data);
    for (const pkg of metadata.packages) {
      if (pkg.source) packages.set(pkg.id, pkg);
    }
  }
  return [...packages.values()].sort((a, b) => compare(a.name, b.name) || compare(a.version, b.version));
}

function append(groups: Map<string, string[]>, key: string, value: string) {
  const group = groups.get(key);
  if (group) group.push(value);
  else groups.set(key, [value]);
}

// Some crates omit notices from their published archives. Reuse reviewed texts by exact version.
function upstreamNotices(section: string) {
  const reviewed = new Map<string, string[]>();
  for (const block of section.replace(/\n````\n?$/, '').split(`\n${separator}\n`).slice(1)) {
    const boundary = block.indexOf('\n\n');
    const body = block.slice(boundary + 2).trim();
    if (boundary < 0 || !body) throw new Error('Malformed Cargo notice block');
    for (const label of block.slice(0, boundary).split('\n')) {
      if (label.startsWith(upstream)) {
        append(reviewed, label.slice(upstream.length), body);
      }
    }
  }
  return reviewed;
}

function readNotice(path: string) {
  const text = readFileSync(path, 'utf8').split(/\r?\n/).map(line => line.trimEnd()).join('\n').trim();
  if (!text) throw new Error(`Empty notice in ${path}`);
  return text;
}

function packageNotices(pkg: CargoPackage) {
  const folder = dirname(pkg.manifest_path);
  const prefix = /^(licen[cs]e|copying|notice|copyright|unlicense|authors)/i;
  const files = readdirSync(folder, { withFileTypes: true })
    .filter(file => file.isFile() && prefix.test(file.name))
    .map(file => join(folder, file.name));
  if (pkg.license_file) files.push(resolve(folder, pkg.license_file));
  return new Set(files.sort().map(readNotice));
}

const original = readFileSync(document, 'utf8');
const [intro, previous, duplicate] = original.replaceAll('\r\n', '\n').split(heading);
if (previous === undefined || duplicate !== undefined) {
  throw new Error(`Expected one Cargo section in ${document}`);
}
const reviewed = upstreamNotices(previous);
const packages = dependencies();
const rune = packages.find(pkg => pkg.name === 'rune');
if (!rune?.source) throw new Error('Missing Rune dependency');
const root = resolve(dirname(rune.manifest_path), '../..');
const revision = rune.source.split('#').at(-1);
const notices = new Map<string, string[]>();
for (const path of runeNotices) append(notices, readNotice(join(root, path)), `Rune / ${path}`);

const inventory: string[] = [];
for (const pkg of packages) {
  const label = `${pkg.name} ${pkg.version}`;
  inventory.push(`${label}    ${pkg.license || 'See notices below'}`);
  if (pkg.source === rune.source) continue;

  const texts = packageNotices(pkg);
  if (texts.size) {
    for (const text of texts) append(notices, text, label);
  } else {
    const saved = reviewed.get(label);
    if (!saved) throw new Error(`Missing notice for ${label}. See docs/releasing.md for upstream notices.`);
    for (const text of saved) append(notices, text, upstream + label);
  }
  const folder = dirname(pkg.manifest_path);
  if (pkg.name === 'rquickjs-sys') {
    append(notices, readNotice(join(folder, 'quickjs/LICENSE')), 'QuickJS (rquickjs-sys)');
  }
  if (pkg.name === 'krilla') {
    append(notices, readNotice(join(folder, 'icc/LICENSE')), 'Color profiles (krilla)');
  }
  if (pkg.name === 'transcribe-cpp-sys') {
    append(notices, readNotice(join(folder, 'ggml/LICENSE')), 'ggml (transcribe-cpp-sys)');
    append(notices, readNotice(join(folder, 'src/third_party/miniz/LICENSE')), 'miniz (transcribe-cpp-sys)');
    append(notices, readNotice(join(folder, 'src/third_party/silero_vad/LICENSE')), 'Silero VAD (transcribe-cpp-sys)');
  }
}

const lines = [
  intro + heading,
  'Windows x64 and macOS arm64, including build tools and optional components.',
  `Rune and procwatch use [anomalyco/rune](https://github.com/anomalyco/rune/tree/${revision}).`,
  'Identical notices are grouped below. Upstream paths refer to their source trees.',
  '',
  '````text',
  ...inventory,
];
for (const [body, labels] of notices) lines.push('', separator, ...labels, '', body);
lines.push('````', '');
const content = lines.join('\n');
if (content !== original) writeFileSync(document, content);
