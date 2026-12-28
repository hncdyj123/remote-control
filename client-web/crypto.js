/**
 * Pure-JS zero-dependency cryptography matching `crates/rc-core/src/crypto.rs` & `config.rs`:
 *  - SHA-256 (FIPS 180-4)
 *  - X25519 (RFC 7748)
 *  - ChaCha20-Poly1305 AEAD (RFC 8439)
 *
 * Works identically in both HTTPS and plain HTTP (`http://<server-ip>:21115/web`)
 * where `window.crypto.subtle` is unavailable in mobile browsers (iOS Safari / Android Chrome).
 */

const textEncoder = new TextEncoder();

export function utf8Bytes(str) {
  return textEncoder.encode(str);
}

export function bytesToHex(bytes) {
  let out = '';
  for (let i = 0; i < bytes.length; i++) {
    out += bytes[i].toString(16).padStart(2, '0');
  }
  return out;
}

export function hexToBytes(hex) {
  const clean = (hex || '').trim();
  if (clean.length % 2 !== 0) {
    throw new Error('Invalid hex length');
  }
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    const v = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
    if (Number.isNaN(v)) throw new Error('Invalid hex character');
    out[i] = v;
  }
  return out;
}

export function randomBytes(len) {
  const out = new Uint8Array(len);
  if (typeof globalThis.crypto !== 'undefined' && globalThis.crypto.getRandomValues) {
    globalThis.crypto.getRandomValues(out);
  } else {
    for (let i = 0; i < len; i++) {
      out[i] = Math.floor(Math.random() * 256);
    }
  }
  return out;
}

export function concatBytes(...arrays) {
  let total = 0;
  for (const a of arrays) total += a.length;
  const out = new Uint8Array(total);
  let off = 0;
  for (const a of arrays) {
    out.set(a, off);
    off += a.length;
  }
  return out;
}

// ============================================================================
// SHA-256 (FIPS 180-4)
// ============================================================================
const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

export function sha256(data) {
  const input = data instanceof Uint8Array ? data : utf8Bytes(String(data));
  const len = input.length;
  const bitLenHi = Math.floor((len * 8) / 0x100000000);
  const bitLenLo = (len * 8) >>> 0;

  const padLen = ((len + 9 + 63) & ~63);
  const buf = new Uint8Array(padLen);
  buf.set(input);
  buf[len] = 0x80;
  const dv = new DataView(buf.buffer);
  dv.setUint32(padLen - 8, bitLenHi, false);
  dv.setUint32(padLen - 4, bitLenLo, false);

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;

  const w = new Uint32Array(64);
  for (let off = 0; off < padLen; off += 64) {
    for (let i = 0; i < 16; i++) {
      w[i] = dv.getUint32(off + i * 4, false);
    }
    for (let i = 16; i < 64; i++) {
      const s0 = ((w[i - 15] >>> 7) | (w[i - 15] << 25)) ^
        ((w[i - 15] >>> 18) | (w[i - 15] << 14)) ^
        (w[i - 15] >>> 3);
      const s1 = ((w[i - 2] >>> 17) | (w[i - 2] << 15)) ^
        ((w[i - 2] >>> 19) | (w[i - 2] << 13)) ^
        (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }

    let a = h0, b = h1, c = h2, d = h3, e = h4, f = h5, g = h6, h = h7;
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[i] + w[i]) >>> 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;

      h = g; g = f; f = e;
      e = (d + temp1) >>> 0;
      d = c; c = b; b = a;
      a = (temp1 + temp2) >>> 0;
    }

    h0 = (h0 + a) >>> 0; h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0; h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0; h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0; h7 = (h7 + h) >>> 0;
  }

  const out = new Uint8Array(32);
  const outDv = new DataView(out.buffer);
  outDv.setUint32(0, h0, false); outDv.setUint32(4, h1, false);
  outDv.setUint32(8, h2, false); outDv.setUint32(12, h3, false);
  outDv.setUint32(16, h4, false); outDv.setUint32(20, h5, false);
  outDv.setUint32(24, h6, false); outDv.setUint32(28, h7, false);
  return out;
}

// ============================================================================
// X25519 (RFC 7748) using native BigInt over GF(2^255 - 19)
// ============================================================================
const P25519 = (1n << 255n) - 19n;
const A24 = 121665n;

function modP(a) {
  const r = a % P25519;
  return r >= 0n ? r : r + P25519;
}

function modPowP(base, exp) {
  let result = 1n;
  let b = modP(base);
  let e = exp;
  while (e > 0n) {
    if (e & 1n) result = (result * b) % P25519;
    b = (b * b) % P25519;
    e >>= 1n;
  }
  return result;
}

function decodeLe256(bytes) {
  let out = 0n;
  for (let i = 31; i >= 0; i--) {
    out = (out << 8n) | BigInt(bytes[i]);
  }
  return out;
}

function encodeLe256(val) {
  const out = new Uint8Array(32);
  let v = modP(val);
  for (let i = 0; i < 32; i++) {
    out[i] = Number(v & 0xffn);
    v >>= 8n;
  }
  return out;
}

export function x25519ScalarMult(scalarBytes, uBytes) {
  const k = new Uint8Array(scalarBytes.slice(0, 32));
  k[0] &= 248;
  k[31] &= 127;
  k[31] |= 64;
  const scalar = decodeLe256(k);

  const uCopy = new Uint8Array(uBytes.slice(0, 32));
  uCopy[31] &= 127;
  const u = decodeLe256(uCopy) % P25519;

  let x1 = u;
  let x2 = 1n;
  let z2 = 0n;
  let x3 = u;
  let z3 = 1n;
  let swap = 0n;

  for (let t = 254n; t >= 0n; t--) {
    const kt = (scalar >> t) & 1n;
    swap ^= kt;
    if (swap === 1n) {
      let tmp = x2; x2 = x3; x3 = tmp;
      tmp = z2; z2 = z3; z3 = tmp;
    }
    swap = kt;

    const A = modP(x2 + z2);
    const AA = modP(A * A);
    const B = modP(x2 - z2);
    const BB = modP(B * B);
    const E = modP(AA - BB);
    const C = modP(x3 + z3);
    const D = modP(x3 - z3);
    const DA = modP(D * A);
    const CB = modP(C * B);
    const dacbSum = modP(DA + CB);
    const dacbDiff = modP(DA - CB);
    x3 = modP(dacbSum * dacbSum);
    z3 = modP(x1 * modP(dacbDiff * dacbDiff));
    x2 = modP(AA * BB);
    z2 = modP(E * modP(AA + modP(A24 * E)));
  }

  if (swap === 1n) {
    let tmp = x2; x2 = x3; x3 = tmp;
    tmp = z2; z2 = z3; z3 = tmp;
  }

  const z2Inv = modPowP(z2, P25519 - 2n);
  return encodeLe256(modP(x2 * z2Inv));
}

const X25519_BASEPOINT = new Uint8Array(32);
X25519_BASEPOINT[0] = 9;

export function generateKeyExchangePair() {
  const secret = randomBytes(32);
  const pub = x25519ScalarMult(secret, X25519_BASEPOINT);
  return {
    secret,
    publicKey: pub,
    publicHex: bytesToHex(pub),
  };
}

// ============================================================================
// ChaCha20-Poly1305 AEAD (RFC 8439)
// ============================================================================
function rotl32(v, n) {
  return ((v << n) | (v >>> (32 - n))) >>> 0;
}

function readLe32(b, off) {
  return (b[off] | (b[off + 1] << 8) | (b[off + 2] << 16) | (b[off + 3] << 24)) >>> 0;
}

function chacha20Block(key32, counter, nonce12, outBlock64) {
  const st = new Uint32Array(16);
  st[0] = 0x61707865;
  st[1] = 0x3320646e;
  st[2] = 0x79622d32;
  st[3] = 0x6b206574;
  for (let i = 0; i < 8; i++) st[4 + i] = readLe32(key32, i * 4);
  st[12] = counter >>> 0;
  st[13] = readLe32(nonce12, 0);
  st[14] = readLe32(nonce12, 4);
  st[15] = readLe32(nonce12, 8);

  const w = new Uint32Array(st);
  for (let i = 0; i < 10; i++) {
    // Column rounds
    qr(w, 0, 4, 8, 12); qr(w, 1, 5, 9, 13); qr(w, 2, 6, 10, 14); qr(w, 3, 7, 11, 15);
    // Diagonal rounds
    qr(w, 0, 5, 10, 15); qr(w, 1, 6, 11, 12); qr(w, 2, 7, 8, 13); qr(w, 3, 4, 9, 14);
  }

  for (let i = 0; i < 16; i++) {
    const v = (w[i] + st[i]) >>> 0;
    const o = i * 4;
    outBlock64[o] = v & 0xff;
    outBlock64[o + 1] = (v >>> 8) & 0xff;
    outBlock64[o + 2] = (v >>> 16) & 0xff;
    outBlock64[o + 3] = (v >>> 24) & 0xff;
  }
}

function qr(x, a, b, c, d) {
  x[a] = (x[a] + x[b]) >>> 0; x[d] = rotl32(x[d] ^ x[a], 16);
  x[c] = (x[c] + x[d]) >>> 0; x[b] = rotl32(x[b] ^ x[c], 12);
  x[a] = (x[a] + x[b]) >>> 0; x[d] = rotl32(x[d] ^ x[a], 8);
  x[c] = (x[c] + x[d]) >>> 0; x[b] = rotl32(x[b] ^ x[c], 7);
}

function chacha20Xor(key32, counter, nonce12, input) {
  const out = new Uint8Array(input.length);
  const block = new Uint8Array(64);
  let ctr = counter >>> 0;
  for (let off = 0; off < input.length; off += 64) {
    chacha20Block(key32, ctr, nonce12, block);
    ctr = (ctr + 1) >>> 0;
    const take = Math.min(64, input.length - off);
    for (let i = 0; i < take; i++) {
      out[off + i] = input[off + i] ^ block[i];
    }
  }
  return out;
}

const POLY_P = (1n << 130n) - 5n;

function leBytesToBigInt(bytes, start, len) {
  let acc = 0n;
  for (let i = len - 1; i >= 0; i--) {
    acc = (acc << 8n) | BigInt(bytes[start + i]);
  }
  return acc;
}

function poly1305Mac(otk32, msg) {
  const rBytes = new Uint8Array(otk32.slice(0, 16));
  rBytes[3] &= 15; rBytes[7] &= 15; rBytes[11] &= 15; rBytes[15] &= 15;
  rBytes[4] &= 252; rBytes[8] &= 252; rBytes[12] &= 252;
  const r = leBytesToBigInt(rBytes, 0, 16);
  const s = leBytesToBigInt(otk32, 16, 16);

  let acc = 0n;
  for (let off = 0; off < msg.length; off += 16) {
    const take = Math.min(16, msg.length - off);
    let n = leBytesToBigInt(msg, off, take);
    n += 1n << BigInt(take * 8);
    acc = ((acc + n) * r) % POLY_P;
  }
  acc = (acc + s) & ((1n << 128n) - 1n);

  const tag = new Uint8Array(16);
  for (let i = 0; i < 16; i++) {
    tag[i] = Number((acc >> BigInt(i * 8)) & 0xffn);
  }
  return tag;
}

function buildPoly1305AeadInput(ciphertext) {
  // Empty AAD (matches Rust chacha20poly1305::Aead::encrypt(nonce, plaintext))
  const ctPad = (16 - (ciphertext.length % 16)) % 16;
  const buf = new Uint8Array(ciphertext.length + ctPad + 16);
  buf.set(ciphertext, 0);
  const dv = new DataView(buf.buffer);
  // AAD length = 0 (u64 LE at buf.length - 16)
  // Ciphertext length (u64 LE at buf.length - 8)
  const ctLen = ciphertext.length;
  dv.setUint32(buf.length - 8, ctLen >>> 0, true);
  dv.setUint32(buf.length - 4, Math.floor(ctLen / 0x100000000) >>> 0, true);
  return buf;
}

export function chacha20Poly1305Encrypt(key32, nonce12, plaintext) {
  const otkBlock = new Uint8Array(64);
  chacha20Block(key32, 0, nonce12, otkBlock);
  const otk = otkBlock.subarray(0, 32);

  const ciphertext = chacha20Xor(key32, 1, nonce12, plaintext);
  const macInput = buildPoly1305AeadInput(ciphertext);
  const tag = poly1305Mac(otk, macInput);

  const out = new Uint8Array(ciphertext.length + 16);
  out.set(ciphertext, 0);
  out.set(tag, ciphertext.length);
  return out;
}

export function chacha20Poly1305Decrypt(key32, nonce12, ciphertextAndTag) {
  if (ciphertextAndTag.length < 16) {
    throw new Error('Ciphertext too short');
  }
  const ctLen = ciphertextAndTag.length - 16;
  const ciphertext = ciphertextAndTag.subarray(0, ctLen);
  const providedTag = ciphertextAndTag.subarray(ctLen);

  const otkBlock = new Uint8Array(64);
  chacha20Block(key32, 0, nonce12, otkBlock);
  const otk = otkBlock.subarray(0, 32);

  const macInput = buildPoly1305AeadInput(ciphertext);
  const expectedTag = poly1305Mac(otk, macInput);

  let diff = 0;
  for (let i = 0; i < 16; i++) {
    diff |= expectedTag[i] ^ providedTag[i];
  }
  if (diff !== 0) {
    throw new Error('AEAD tag verification failed');
  }

  return chacha20Xor(key32, 1, nonce12, ciphertext);
}

// ============================================================================
// RemoteControl E2EE SessionCipher & Auth Proof Helpers
// ============================================================================
export class SessionCipher {
  constructor(keyBytes32) {
    this.key = new Uint8Array(keyBytes32.slice(0, 32));
    this.txSeq = 1n;
  }

  static derive(localSecret32, peerPublicHex, sessionId) {
    const peerPub = hexToBytes(peerPublicHex);
    if (peerPub.length !== 32) {
      throw new Error('Invalid peer public key length');
    }
    const shared = x25519ScalarMult(localSecret32, peerPub);
    const keyBytes = sha256(
      concatBytes(
        utf8Bytes('rc-e2ee-v1:'),
        shared,
        utf8Bytes(':'),
        utf8Bytes(sessionId),
      ),
    );
    return new SessionCipher(keyBytes);
  }

  encrypt(directionTag, plaintext) {
    const seq = this.txSeq;
    this.txSeq += 1n;
    const nonce = new Uint8Array(12);
    nonce[0] = directionTag & 0xff;
    const ndv = new DataView(nonce.buffer);
    ndv.setBigUint64(4, seq, false);

    const ct = chacha20Poly1305Encrypt(this.key, nonce, plaintext);
    const out = new Uint8Array(9 + ct.length);
    out[0] = directionTag & 0xff;
    const odv = new DataView(out.buffer);
    odv.setBigUint64(1, seq, false);
    out.set(ct, 9);
    return out;
  }

  decrypt(packet) {
    if (packet.length < 25) {
      throw new Error('Encrypted packet too short');
    }
    const nonce = new Uint8Array(12);
    nonce[0] = packet[0];
    nonce.set(packet.subarray(1, 9), 4);
    return chacha20Poly1305Decrypt(this.key, nonce, packet.subarray(9));
  }
}

export function computePasswordSecret(rawCode) {
  const trimmed = (rawCode || '').trim();
  return bytesToHex(sha256(utf8Bytes(`rc-pass-v1:${trimmed}`)));
}

export function buildAuthProof(sessionId, targetDeviceId, rawCode) {
  const secret = computePasswordSecret(rawCode);
  return bytesToHex(sha256(utf8Bytes(`${sessionId}:${targetDeviceId}:${secret}`)));
}
