#!/usr/bin/env node
import {spawn} from 'node:child_process';
import {createConnection, createServer} from 'node:net';
import {createInterface} from 'node:readline';
import {mkdir, readFile, writeFile, rm, access} from 'node:fs/promises';
import {existsSync} from 'node:fs';
import {dirname, join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {once} from 'node:events';

const skillDir = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = resolve(skillDir, '../../..');
const binary = join(repoRoot, 'target/debug/gijiroku-mcp');
const speech = join(repoRoot, 'binaries/speech-aarch64-apple-darwin');

function arg(name, fallback) {
  const index = process.argv.indexOf(name);
  if (index === -1) return fallback;
  return process.argv[index + 1];
}

function requiredRunDir() {
  const runDir = arg('--run-dir');
  if (!runDir) throw new Error('Pass --run-dir <absolute path>');
  return resolve(runDir);
}

async function rpcClient(child) {
  const pending = new Map();
  let nextId = 0;
  createInterface({input: child.stdout}).on('line', line => {
    const message = JSON.parse(line);
    const resolvePending = pending.get(message.id);
    pending.delete(message.id);
    resolvePending?.(message);
  });
  const rpc = (method, params = {}) => {
    const id = ++nextId;
    return new Promise((resolve, reject) => {
      pending.set(id, resolve);
      child.stdin.write(JSON.stringify({jsonrpc: '2.0', id, method, params}) + '\n', error => {
        if (error) reject(error);
      });
    });
  };
  return {rpc};
}

async function serve(runDir) {
  const data = join(runDir, 'data');
  const models = join(runDir, 'models');
  await mkdir(data, {recursive: true});
  await mkdir(models, {recursive: true});
  const child = spawn(binary, [speech, data, models], {stdio: ['pipe', 'pipe', 'pipe']});
  const stderr = [];
  child.stderr.on('data', chunk => stderr.push(chunk));
  await writeFile(join(runDir, 'server.pid'), String(child.pid));
  const {rpc} = await rpcClient(child);
  const initialized = await rpc('initialize', {protocolVersion: '2025-11-25'});
  const sockPath = join(runDir, 'control.sock');
  const server = createServer(socket => {
    const lines = createInterface({input: socket});
    lines.on('line', async line => {
      try {
        const request = JSON.parse(line);
        if (request.cmd === 'rpc') {
          socket.write(JSON.stringify(await rpc(request.method, request.params ?? {})) + '\n');
          return;
        }
        if (request.cmd === 'doctor') {
          const status = await rpc('tools/call', {name: 'recording_status', arguments: {}});
          socket.write(JSON.stringify({
            serverPid: child.pid,
            supervisorPid: process.pid,
            binary,
            speech,
            data,
            models,
            initialize: initialized.result,
            status,
            stderr: Buffer.concat(stderr).toString('utf8'),
            alive: child.exitCode === null && child.signalCode === null,
          }) + '\n');
          return;
        }
        if (request.cmd === 'cleanup') {
          socket.write(JSON.stringify({ok: true}) + '\n');
          socket.end();
          server.close();
          child.stdin.end();
          return;
        }
        socket.write(JSON.stringify({error: 'unknown command'}) + '\n');
      } catch (error) {
        socket.write(JSON.stringify({error: String(error)}) + '\n');
      }
    });
  });
  await new Promise((resolve, reject) => {
    server.listen(sockPath, resolve);
    server.on('error', reject);
  });
  await writeFile(join(runDir, 'ready'), 'ready\n');
  const exited = once(child, 'exit');
  await Promise.race([once(server, 'close'), exited]);
  if (child.exitCode === null && child.signalCode === null) {
    child.stdin.end();
    await exited;
  }
}

async function send(runDir, payload) {
  const socket = createConnection(join(runDir, 'control.sock'));
  await once(socket, 'connect');
  socket.write(JSON.stringify(payload) + '\n');
  const [line] = await once(createInterface({input: socket}), 'line');
  socket.end();
  return JSON.parse(line);
}

async function waitReady(runDir) {
  for (let i = 0; i < 50; i++) {
    if (existsSync(join(runDir, 'ready')) && existsSync(join(runDir, 'control.sock'))) return;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  throw new Error(`supervisor did not become ready in ${runDir}`);
}

const command = process.argv[2];
if (command === 'serve') {
  await serve(requiredRunDir());
} else if (command === 'launch') {
  const runDir = requiredRunDir();
  await access(binary);
  await access(speech);
  await mkdir(runDir, {recursive: true});
  if (existsSync(join(runDir, 'supervisor.pid'))) {
    throw new Error(`run dir already launched: ${runDir}`);
  }
  const supervisor = spawn(process.execPath, [fileURLToPath(import.meta.url), 'serve', '--run-dir', runDir], {
    detached: true,
    stdio: 'ignore',
  });
  supervisor.unref();
  await writeFile(join(runDir, 'supervisor.pid'), String(supervisor.pid));
  await waitReady(runDir);
  const doctor = await send(runDir, {cmd: 'doctor'});
  process.stdout.write(JSON.stringify({runDir, ...doctor}, null, 2) + '\n');
} else if (command === 'doctor') {
  const runDir = requiredRunDir();
  const doctor = await send(runDir, {cmd: 'doctor'});
  const status = doctor.status?.result?.structuredContent ?? {};
  const problems = [];
  if (!doctor.alive) problems.push('server process is not running');
  if (doctor.initialize?.serverInfo?.name !== 'gijiroku-mcp') problems.push('initialize did not identify gijiroku-mcp');
  if (status.dataDirectory !== join(runDir, 'data')) problems.push(`data directory is ${status.dataDirectory}`);
  if (status.modelDirectory !== join(runDir, 'models')) problems.push(`model directory is ${status.modelDirectory}`);
  if (String(status.dataDirectory ?? '').includes('Application Support/gijiroku-mcp')) {
    problems.push('refusing to drive the installed Application Support instance');
  }
  const report = {ok: problems.length === 0, problems, ...doctor, status: status};
  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
  if (problems.length) process.exit(1);
} else if (command === 'call') {
  const runDir = requiredRunDir();
  const name = arg('--name');
  if (!name) throw new Error('Pass --name <tool>');
  const args = JSON.parse(arg('--args', '{}'));
  const response = await send(runDir, {cmd: 'rpc', method: 'tools/call', params: {name, arguments: args}});
  process.stdout.write(JSON.stringify(response, null, 2) + '\n');
  if (response.result?.isError) process.exit(2);
} else if (command === 'rpc') {
  const runDir = requiredRunDir();
  const method = arg('--method');
  if (!method) throw new Error('Pass --method <jsonrpc method>');
  const params = JSON.parse(arg('--params', '{}'));
  const response = await send(runDir, {cmd: 'rpc', method, params});
  process.stdout.write(JSON.stringify(response, null, 2) + '\n');
} else if (command === 'cleanup') {
  const runDir = requiredRunDir();
  const supervisorPid = Number(await readFile(join(runDir, 'supervisor.pid'), 'utf8').catch(() => ''));
  const serverPid = Number(await readFile(join(runDir, 'server.pid'), 'utf8').catch(() => ''));
  try { await send(runDir, {cmd: 'cleanup'}); } catch { /* supervisor may already be gone */ }
  for (const pid of [serverPid, supervisorPid]) {
    if (!pid) continue;
    for (let i = 0; i < 30; i++) {
      try { process.kill(pid, 0); } catch { break; }
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    try { process.kill(pid, 0); process.kill(pid, 'SIGTERM'); } catch { /* already exited */ }
  }
  await rm(join(runDir, 'control.sock'), {force: true});
  await rm(join(runDir, 'ready'), {force: true});
  process.stdout.write(JSON.stringify({cleaned: true, runDir, supervisorPid, serverPid}) + '\n');
} else {
  throw new Error('Usage: control-gijiroku.mjs launch|doctor|call|rpc|cleanup|serve --run-dir DIR');
}
