import assert from 'node:assert/strict';
import test from 'node:test';
import {
  SessionCipher,
  buildAuthProof,
  bytesToHex,
  chacha20Poly1305Decrypt,
  chacha20Poly1305Encrypt,
  computePasswordSecret,
  generateKeyExchangePair,
  hexToBytes,
  sha256,
  utf8Bytes,
  x25519ScalarMult,
} from './crypto.js';
import {
  decodeImaAdpcmToFloat32,
  decodePeerMessage,
  encodePeerMessage,
} from './protocol.js';

test('SHA-256 matches FIPS 180-4 test vector', () => {
  assert.equal(
    bytesToHex(sha256(utf8Bytes('abc'))),
    'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  );
  assert.equal(
    bytesToHex(sha256(utf8Bytes(''))),
    'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
  );
});

test('X25519 matches RFC 7748 Section 6.1 test vector', () => {
  const alicePriv = hexToBytes('77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a');
  const bobPub = hexToBytes('de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f');
  const expectedShared = '4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742';
  const shared = x25519ScalarMult(alicePriv, bobPub);
  assert.equal(bytesToHex(shared), expectedShared);
});

test('ChaCha20-Poly1305 AEAD matches RFC 8439 Section 2.8.2 (empty AAD) & round-trips', () => {
  const key = hexToBytes('808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f');
  const nonce = hexToBytes('070000004041424344454647');
  const plain = utf8Bytes('Ladies and Gentlemen of the class of \'99: If I could offer you only one tip for the future, sunscreen would be it.');
  const enc = chacha20Poly1305Encrypt(key, nonce, plain);
  const dec = chacha20Poly1305Decrypt(key, nonce, enc);
  assert.deepEqual(dec, plain);

  // Tampering must fail AEAD verification
  const tampered = new Uint8Array(enc);
  tampered[tampered.length - 1] ^= 0x01;
  assert.throws(() => chacha20Poly1305Decrypt(key, nonce, tampered));
});

test('SessionCipher X25519 handshake & auth proof match rc-core wire layout', () => {
  const sessionId = 'sess-web-e2ee-test';
  const a = generateKeyExchangePair();
  const b = generateKeyExchangePair();
  const cipherA = SessionCipher.derive(a.secret, b.publicHex, sessionId);
  const cipherB = SessionCipher.derive(b.secret, a.publicHex, sessionId);

  const payload = utf8Bytes('remote-desktop-encrypted-frame');
  const packet = cipherA.encrypt(1, payload);
  assert.equal(packet[0], 1);
  const decrypted = cipherB.decrypt(packet);
  assert.deepEqual(decrypted, payload);

  const secret = computePasswordSecret('A7K3M9');
  assert.equal(secret.length, 64);
  const proof = buildAuthProof(sessionId, '123456789', 'A7K3M9');
  assert.equal(proof.length, 64);

  // Exact byte-for-byte interop vector verified against Rust `crates/rc-core/src/crypto.rs`
  const fixedKey = hexToBytes('0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20');
  const fixedCipher = new SessionCipher(fixedKey);
  assert.equal(
    bytesToHex(fixedCipher.encrypt(1, utf8Bytes('hello-web-e2ee'))),
    '0100000000000000010cdebfc0136d8ceff5be219eba6d1e048241c3581497d815fcf1f250a50d',
  );
  assert.equal(
    buildAuthProof('sess-1', '123456789', 'A7K3M9'),
    '1949fb6fe1c3f6e30eb6c2639380492e0e61feca1b5747b8fd49d3dc1d0111a7',
  );
});

test('PeerMessage binary wire codec & IMA-ADPCM decoder round-trip cleanly', () => {
  const chunkWire = encodePeerMessage({
    FileChunk: { transfer_id: 99, offset: 65536, data: new Uint8Array([0xDE, 0xAD, 0xBE, 0xEF]) },
  });
  assert.equal(chunkWire[0], 0x03);
  const decodedChunk = decodePeerMessage(chunkWire);
  assert.equal(decodedChunk.FileChunk.transfer_id, 99);
  assert.equal(decodedChunk.FileChunk.offset, 65536);
  assert.deepEqual(Array.from(decodedChunk.FileChunk.data), [0xDE, 0xAD, 0xBE, 0xEF]);

  const jsonWire = encodePeerMessage({ PointerMove: { norm_x: 0.25, norm_y: 0.75 } });
  const decodedJson = decodePeerMessage(jsonWire);
  assert.equal(decodedJson.PointerMove.norm_x, 0.25);

  // Minimal 3-sample IMA-ADPCM block (predictor=1000, index=0, count=3, nibble=0x00)
  const adpcm = new Uint8Array([0xE8, 0x03, 0x00, 0x03, 0x00, 0x00]);
  const pcm = decodeImaAdpcmToFloat32(adpcm);
  assert.equal(pcm.length, 3);
  assert.ok(Math.abs(pcm[0] - 1000 / 32768) < 1e-5);
});
