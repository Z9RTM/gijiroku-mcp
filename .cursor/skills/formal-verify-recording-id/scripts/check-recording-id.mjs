#!/usr/bin/env node
import {mkdtemp, readFile, writeFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join, resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');
const sourcePath = join(repoRoot, 'src/main.rs');
const mutate = process.argv.includes('--mutate-drop-digit-check');

function extractRecordingId(source) {
  const match = source.match(/fn recording_id\(id: &str\) -> bool \{[\s\S]*?\n\}/);
  if (!match) throw new Error('src/main.rs no longer contains fn recording_id(id: &str) -> bool');
  return match[0];
}

function mutateDropDigitCheck(fnSource) {
  const mutated = fnSource
    .replace('&& time.bytes().all(|b| b.is_ascii_digit())', '&& true')
    .replace('&& pid.bytes().all(|b| b.is_ascii_digit())', '&& true')
    .replace('&& time.parse::<u64>().is_ok()', '&& true')
    .replace('&& pid.parse::<u32>().is_ok()', '&& true');
  if (mutated === fnSource) throw new Error('digit-check mutation did not apply; update the checker');
  return mutated;
}

function* boundedStrings(alphabet, maxLen) {
  yield '';
  const chars = [...alphabet];
  const walk = function* (prefix, remaining) {
    if (remaining === 0) return;
    for (const ch of chars) {
      const next = prefix + ch;
      yield next;
      yield* walk(next, remaining - 1);
    }
  };
  yield* walk('', maxLen);
}

function expectedAccept(id) {
  const parts = id.split('-');
  if (parts.length !== 2) return false;
  const [time, pid] = parts;
  if (!/^[0-9]+$/.test(time) || !/^[0-9]+$/.test(pid)) return false;
  try {
    if (BigInt(time) > 18446744073709551615n) return false;
    if (BigInt(pid) > 4294967295n) return false;
  } catch {
    return false;
  }
  return true;
}

function pathEscapes(id) {
  return id.includes('/') || id.includes('\\') || id.includes('..') || id.includes('\0') || id.startsWith('.');
}

const extras = [
  '../speech',
  '1-1/../../etc/passwd',
  '..-1',
  '1-..',
  '1-1.jsonl',
  '1--1',
  '-1',
  '1-',
  '1-1-1',
  '01-01',
  '1-1\0',
  '１-1',
  '1-4294967295',
  '1-4294967296',
  '18446744073709551615-1',
  '18446744073709551616-1',
  'abc-1',
  '1-abc',
  '+1-1',
  '1-+1',
];

const source = await readFile(sourcePath, 'utf8');
let fnSource = extractRecordingId(source);
if (mutate) fnSource = mutateDropDigitCheck(fnSource);

const work = await mkdtemp(join(tmpdir(), 'recording-id-check-'));
const rsPath = join(work, 'check.rs');
const binPath = join(work, 'check');
const harness = `${fnSource}

fn main() {
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).unwrap();
    for line in input.split('\\n') {
        if line.is_empty() { continue; }
        let id = line;
        println!("{}\\t{}", if recording_id(id) { "A" } else { "R" }, id);
    }
}
`;
await writeFile(rsPath, harness);
const compiled = spawnSync('rustc', ['--edition', '2021', '-O', rsPath, '-o', binPath], {encoding: 'utf8'});
if (compiled.status !== 0) {
  console.error(compiled.stderr);
  await rm(work, {recursive: true, force: true});
  process.exit(1);
}

const candidates = [...boundedStrings('0123456789-/.a\\', 5), ...extras];
const ran = spawnSync(binPath, {input: candidates.join('\n') + '\n', encoding: 'utf8', maxBuffer: 20_000_000});
await rm(work, {recursive: true, force: true});
if (ran.status !== 0) {
  console.error(ran.stderr);
  process.exit(1);
}

const failures = [];
for (const line of ran.stdout.split('\n')) {
  if (!line) continue;
  const accepted = line.startsWith('A\t');
  const id = line.slice(2);
  const shouldAccept = expectedAccept(id);
  if (accepted !== shouldAccept) {
    failures.push({id, accepted, shouldAccept});
  }
  if (accepted && pathEscapes(id)) {
    failures.push({id, accepted, reason: 'accepted id can escape recordings/'});
  }
  if (accepted) {
    const joined = join('/data/recordings', `${id}.jsonl`);
    if (!joined.startsWith('/data/recordings/')) {
      failures.push({id, accepted, reason: `joined path escaped: ${joined}`});
    }
  }
}

const report = {
  source: 'src/main.rs::recording_id',
  mutate,
  checked: candidates.length,
  failures: failures.slice(0, 20),
  failureCount: failures.length,
};
console.log(JSON.stringify(report, null, 2));
if (failures.length) process.exit(1);
