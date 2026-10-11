import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, generateKeyPairSync, randomBytes, sign, verify, X509Certificate } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import https from 'node:https';

const MAX_BODY = 16 * 1024;
const hash = value => createHash('sha256').update(value).digest('hex');
const b64 = value => Buffer.from(value).toString('base64url');
const fromB64 = value => Buffer.from(value, 'base64url');
const signText = (key, value) => b64(sign(null, Buffer.from(value), key));

function makeCertificate(directory, stem) {
  const keyPath = join(directory, `${stem}-key.pem`);
  const certPath = join(directory, `${stem}-cert.pem`);
  execFileSync('openssl', [
    'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-keyout', keyPath, '-out', certPath, '-subj', '/CN=127.0.0.1',
    '-addext', 'subjectAltName=IP:127.0.0.1',
    '-addext', 'basicConstraints=critical,CA:TRUE',
  ], { stdio: 'ignore' });
  return { key: readFileSync(keyPath), cert: readFileSync(certPath) };
}

function send(agent, port, method, path, headers = {}, body = '') {
  return new Promise((resolve, reject) => {
    const request = https.request({
      host: '127.0.0.1', port, method, path, agent,
      headers: { 'content-length': Buffer.byteLength(body), ...headers },
    }, response => {
      const chunks = [];
      response.on('data', chunk => chunks.push(chunk));
      response.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let value;
        try { value = text ? JSON.parse(text) : undefined; } catch { value = text; }
        resolve({ status: response.statusCode, value });
      });
    });
    request.on('error', reject);
    request.end(body);
  });
}

async function readLimited(request) {
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    if (size > MAX_BODY) throw new Error('body_too_large');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString('utf8');
}

async function startReceiver(tls, { approval = true } = {}) {
  const devices = new Map();
  const pendingChallenges = new Map();
  const idempotentResults = new Map();
  const accepted = [];
  const sessionId = b64(randomBytes(16));
  const pairingSecret = b64(randomBytes(32));
  const pairingChallenge = b64(randomBytes(32));
  const expiresAt = Date.now() + 30_000;
  let pairingUsed = false;

  const server = https.createServer(tls, async (request, response) => {
    const reply = (status, value) => {
      response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' });
      response.end(value === undefined ? '' : JSON.stringify(value));
    };
    try {
      if (request.method === 'POST' && request.url === '/v1/pair') {
        const input = JSON.parse(await readLimited(request));
        if (pairingUsed || Date.now() > expiresAt || input.sessionId !== sessionId
          || input.secret !== pairingSecret) return reply(401, { error: 'pairing_expired_or_invalid' });
        const publicKey = Buffer.from(input.publicKey, 'base64url');
        if (publicKey.length > 1024) return reply(400, { error: 'invalid_device_key' });
        const key = createPublicKey({ key: publicKey, format: 'der', type: 'spki' });
        const proofMessage = `${sessionId}\n${pairingChallenge}\n${pairingSecret}`;
        if (!verify(null, Buffer.from(proofMessage), key, fromB64(input.proof))) {
          return reply(401, { error: 'invalid_device_proof' });
        }
        pairingUsed = true;
        if (!approval) return reply(403, { error: 'user_rejected_pairing' });
        const id = hash(publicKey).slice(0, 24);
        const nextChallenge = b64(randomBytes(32));
        devices.set(id, key);
        pendingChallenges.set(id, nextChallenge);
        return reply(200, { deviceId: id, requestChallenge: nextChallenge });
      }

      if (request.method === 'GET' && request.url?.startsWith('/v1/challenge?deviceId=')) {
        const id = decodeURIComponent(request.url.split('=').at(-1));
        if (!devices.has(id)) return reply(401, { error: 'unknown_device' });
        const challenge = b64(randomBytes(32));
        pendingChallenges.set(id, challenge);
        return reply(200, { challenge });
      }

      if (request.method === 'POST' && request.url === '/v1/inbox') {
        const id = request.headers['x-vemi-device'];
        const nonce = request.headers['x-vemi-nonce'];
        const key = devices.get(id);
        if (!key || !nonce || pendingChallenges.get(id) !== nonce) {
          return reply(401, { error: 'unknown_device_or_replay' });
        }
        const raw = await readLimited(request);
        const signature = request.headers['x-vemi-signature'];
        const canonical = `POST\n/v1/inbox\n${nonce}\n${hash(raw)}`;
        if (!verify(null, Buffer.from(canonical), key, fromB64(signature ?? ''))) {
          return reply(401, { error: 'invalid_signature' });
        }
        pendingChallenges.delete(id);
        const item = JSON.parse(raw);
        if (!['text', 'url'].includes(item.type) || typeof item.transferId !== 'string'
          || typeof item.payload !== 'string') return reply(400, { error: 'invalid_payload' });
        const transferKey = `${id}:${item.transferId}`;
        const prior = idempotentResults.get(transferKey);
        if (prior) {
          if (prior.bodyHash !== hash(raw)) return reply(409, { error: 'transfer_id_conflict' });
          return reply(202, prior.receipt);
        }
        const receipt = { receivedId: b64(randomBytes(12)) };
        idempotentResults.set(transferKey, { bodyHash: hash(raw), receipt });
        accepted.push(item);
        return reply(202, receipt);
      }
      reply(404, { error: 'not_found' });
    } catch (error) {
      reply(error.message === 'body_too_large' ? 413 : 400, { error: 'request_rejected' });
    }
  });

  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const port = server.address().port;
  const fingerprint = new X509Certificate(tls.cert).fingerprint256.replaceAll(':', '').toLowerCase();
  const agent = new https.Agent({
    ca: tls.cert,
    rejectUnauthorized: true,
    checkServerIdentity: (_host, certificate) => certificate.fingerprint256?.replaceAll(':', '').toLowerCase() === fingerprint
      ? undefined : new Error('server_pin_mismatch'),
  });
  return {
    server, port, agent, devices, pendingChallenges, accepted, sessionId, pairingSecret,
    pairingChallenge, fingerprint,
    close: () => new Promise(resolve => { agent.destroy(); server.close(resolve); }),
  };
}

async function pair(receiver, device, secret = receiver.pairingSecret) {
  const publicKey = device.publicKey.export({ format: 'der', type: 'spki' });
  const proof = signText(device.privateKey,
    `${receiver.sessionId}\n${receiver.pairingChallenge}\n${secret}`);
  const body = JSON.stringify({
    sessionId: receiver.sessionId, secret, publicKey: b64(publicKey), proof,
  });
  return send(receiver.agent, receiver.port, 'POST', '/v1/pair', { 'content-type': 'application/json' }, body);
}

async function signedSend(receiver, device, paired, item, challenge = paired.requestChallenge) {
  const body = JSON.stringify(item);
  const canonical = `POST\n/v1/inbox\n${challenge}\n${hash(body)}`;
  return send(receiver.agent, receiver.port, 'POST', '/v1/inbox', {
    'content-type': 'application/json',
    'x-vemi-device': paired.deviceId,
    'x-vemi-nonce': challenge,
    'x-vemi-signature': signText(device.privateKey, canonical),
  }, body);
}

const temp = mkdtempSync(join(tmpdir(), 'vemi-nearby-poc-'));
let receiver;
let deniedReceiver;
let rogueReceiver;
try {
  const trustedTls = makeCertificate(temp, 'desktop');
  const device = generateKeyPairSync('ed25519');
  receiver = await startReceiver(trustedTls);

  assert.notEqual(receiver.fingerprint, ''); // The synthetic QR carries the exact server pin.
  assert.equal((await pair(receiver, device, 'wrong-secret')).status, 401);
  const paired = await pair(receiver, device);
  assert.equal(paired.status, 200);

  const transfer = { transferId: b64(randomBytes(16)), type: 'text', payload: 'EXAMPLE: synthetic note' };
  const firstSend = await signedSend(receiver, device, paired.value, transfer);
  assert.equal(firstSend.status, 202);
  assert.equal(receiver.accepted.length, 1);
  assert.equal((await signedSend(receiver, device, paired.value, transfer)).status, 401); // Replay nonce.

  const challenge = await send(receiver.agent, receiver.port, 'GET', `/v1/challenge?deviceId=${paired.value.deviceId}`);
  const retry = await signedSend(receiver, device, paired.value, transfer, challenge.value.challenge);
  assert.equal(retry.status, 202);
  assert.deepEqual(retry.value, firstSend.value); // New nonce + same transfer ID returns same receipt.
  assert.equal(receiver.accepted.length, 1); // Idempotent; no duplicate pending item.

  const oversizedChallenge = await send(receiver.agent, receiver.port, 'GET', `/v1/challenge?deviceId=${paired.value.deviceId}`);
  const oversized = JSON.stringify({ transferId: 'too-large', type: 'text', payload: 'x'.repeat(MAX_BODY) });
  const oversizedCanonical = `POST\n/v1/inbox\n${oversizedChallenge.value.challenge}\n${hash(oversized)}`;
  const tooLarge = await send(receiver.agent, receiver.port, 'POST', '/v1/inbox', {
    'x-vemi-device': paired.value.deviceId,
    'x-vemi-nonce': oversizedChallenge.value.challenge,
    'x-vemi-signature': signText(device.privateKey, oversizedCanonical),
  }, oversized);
  assert.equal(tooLarge.status, 413);

  const unknown = await send(receiver.agent, receiver.port, 'GET', '/v1/challenge?deviceId=unknown');
  assert.equal(unknown.status, 401);
  receiver.devices.delete(paired.value.deviceId); // Desktop's local revoke operation.
  const revoked = await send(receiver.agent, receiver.port, 'GET', `/v1/challenge?deviceId=${paired.value.deviceId}`);
  assert.equal(revoked.status, 401);

  deniedReceiver = await startReceiver(trustedTls, { approval: false });
  const deniedDevice = generateKeyPairSync('ed25519');
  assert.equal((await pair(deniedReceiver, deniedDevice)).status, 403);
  assert.equal(deniedReceiver.devices.size, 0);

  rogueReceiver = await startReceiver(makeCertificate(temp, 'rogue'));
  await assert.rejects(
    pair({ ...rogueReceiver, agent: receiver.agent, sessionId: rogueReceiver.sessionId,
      pairingSecret: rogueReceiver.pairingSecret, pairingChallenge: rogueReceiver.pairingChallenge }, generateKeyPairSync('ed25519')),
    /certificate|self-signed|issuer|server_pin_mismatch/i,
  );

  console.log('PASS: pinned TLS, explicit pairing, device proof, replay/idempotency, rejection, and revoke (loopback only)');
} finally {
  if (rogueReceiver) await rogueReceiver.close();
  if (deniedReceiver) await deniedReceiver.close();
  if (receiver) await receiver.close();
  rmSync(temp, { recursive: true, force: true });
}
