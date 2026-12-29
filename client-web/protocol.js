/**
 * Wire protocol codecs, IMA-ADPCM audio decoder, and WebSocket signaling/relay client
 * aligned byte-for-byte with `crates/rc-core/src/protocol.rs` & `audio.rs`.
 */
import {
  SessionCipher,
  buildAuthProof,
  bytesToHex,
  generateKeyExchangePair,
  sha256,
  utf8Bytes,
} from './crypto.js';

const textDecoder = new TextDecoder();

const BIN_VIDEO_FRAME = 0x01;
const BIN_VIDEO_TILES = 0x02;
const BIN_FILE_CHUNK = 0x03;
const BIN_AUDIO_FRAME = 0x04;
const BIN_VIDEO_H264 = 0x05;

export const QUALITY_PRESETS = [
  { index: 0, id: 'Smooth', short: '720P', label: '流畅 (720P)' },
  { index: 1, id: 'Balanced', short: '1080P', label: '均衡 (1080P)' },
  { index: 2, id: 'High', short: '2K', label: '2K 超清' },
  { index: 3, id: 'Ultra4K', short: '4K', label: '4K 极清' },
  { index: 4, id: 'Original8K', short: '8K', label: '8K 原画' },
];

export function normalizeDeviceId(raw) {
  return String(raw || '').replace(/[^0-9]/g, '');
}

export function formatDeviceId(raw) {
  const d = normalizeDeviceId(raw);
  if (d.length === 9) return `${d.slice(0, 3)} ${d.slice(3, 6)} ${d.slice(6, 9)}`;
  return d;
}

export function generateWebDeviceId() {
  const key = 'rc_web_device_id';
  const saved = localStorage.getItem(key);
  if (saved && /^\d{9}$/.test(saved)) return saved;
  const first = 1 + Math.floor(Math.random() * 9);
  let rest = '';
  for (let i = 0; i < 8; i++) rest += Math.floor(Math.random() * 10);
  const id = `${first}${rest}`;
  localStorage.setItem(key, id);
  return id;
}

// ============================================================================
// PeerMessage Binary + JSON Wire Codec
// ============================================================================
export function encodePeerMessage(msg) {
  if (msg && msg.FileChunk) {
    const { transfer_id, offset, data } = msg.FileChunk;
    const payload = data instanceof Uint8Array ? data : new Uint8Array(data);
    const out = new Uint8Array(13 + payload.length);
    out[0] = BIN_FILE_CHUNK;
    const dv = new DataView(out.buffer);
    dv.setUint32(1, transfer_id >>> 0, false);
    dv.setBigUint64(5, BigInt(offset), false);
    out.set(payload, 13);
    return out;
  }
  return utf8Bytes(JSON.stringify(msg));
}

export function decodePeerMessage(bytes) {
  if (!bytes || bytes.length === 0) return null;
  const tag = bytes[0];
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  if (tag === BIN_VIDEO_FRAME && bytes.length >= 13) {
    return {
      VideoFrame: {
        seq: dv.getUint32(1, false),
        width: dv.getUint32(5, false),
        height: dv.getUint32(9, false),
        jpeg_bytes: bytes.subarray(13),
      },
    };
  }

  if (tag === BIN_VIDEO_TILES && bytes.length >= 15) {
    const seq = dv.getUint32(1, false);
    const frame_width = dv.getUint32(5, false);
    const frame_height = dv.getUint32(9, false);
    const count = dv.getUint16(13, false);
    let pos = 15;
    const tiles = [];
    for (let i = 0; i < count; i++) {
      if (pos + 12 > bytes.length) return null;
      const x = dv.getUint16(pos, false);
      const y = dv.getUint16(pos + 2, false);
      const w = dv.getUint16(pos + 4, false);
      const h = dv.getUint16(pos + 6, false);
      const len = dv.getUint32(pos + 8, false);
      pos += 12;
      if (pos + len > bytes.length) return null;
      tiles.push({ x, y, w, h, jpeg_bytes: bytes.subarray(pos, pos + len) });
      pos += len;
    }
    return { VideoTiles: { seq, frame_width, frame_height, tiles } };
  }

  if (tag === BIN_FILE_CHUNK && bytes.length >= 13) {
    return {
      FileChunk: {
        transfer_id: dv.getUint32(1, false),
        offset: Number(dv.getBigUint64(5, false)),
        data: bytes.subarray(13),
      },
    };
  }

  if (tag === BIN_AUDIO_FRAME && bytes.length >= 11) {
    return {
      AudioFrame: {
        seq: dv.getUint32(1, false),
        sample_rate: dv.getUint32(5, false),
        channels: dv.getUint16(9, false),
        adpcm_bytes: bytes.subarray(11),
      },
    };
  }

  if (tag === BIN_VIDEO_H264 && bytes.length >= 14) {
    return {
      VideoH264Frame: {
        seq: dv.getUint32(1, false),
        width: dv.getUint32(5, false),
        height: dv.getUint32(9, false),
        is_keyframe: bytes[13] !== 0,
        annex_b: bytes.subarray(14),
      },
    };
  }

  try {
    return JSON.parse(textDecoder.decode(bytes));
  } catch {
    return null;
  }
}

// ============================================================================
// Pure-JS IMA-ADPCM 4:1 Audio Decoder + Web Audio Player
// ============================================================================
const IMA_INDEX_TABLE = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE = [
  7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45,
  50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230,
  253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
  1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327,
  3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442,
  11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
  32767,
];

export function decodeImaAdpcmToFloat32(block) {
  if (!block || block.length < 5) return new Float32Array(0);
  const dv = new DataView(block.buffer, block.byteOffset, block.byteLength);
  let predictor = dv.getInt16(0, true);
  let index = Math.max(0, Math.min(88, block[2]));
  const count = dv.getUint16(3, true);
  if (count === 0) return new Float32Array(0);

  const out = new Float32Array(count);
  let pos = 0;
  out[pos++] = predictor / 32768.0;

  for (let i = 5; i < block.length && pos < count; i++) {
    const byte = block[i];
    for (let s = 0; s < 2 && pos < count; s++) {
      const code = (byte >> (s * 4)) & 0x0f;
      const step = IMA_STEP_TABLE[index];
      let vpdiff = step >> 3;
      if (code & 4) vpdiff += step;
      if (code & 2) vpdiff += step >> 1;
      if (code & 1) vpdiff += step >> 2;
      predictor = (code & 8) ? (predictor - vpdiff) : (predictor + vpdiff);
      if (predictor > 32767) predictor = 32767;
      else if (predictor < -32768) predictor = -32768;
      index = Math.max(0, Math.min(88, index + IMA_INDEX_TABLE[code]));
      out[pos++] = predictor / 32768.0;
    }
  }
  return out;
}

export class WebAudioPlayer {
  constructor() {
    this.ctx = null;
    this.nextTime = 0;
    this.enabled = false;
  }

  start() {
    this.enabled = true;
    if (!this.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (AC) this.ctx = new AC();
    }
    if (this.ctx && this.ctx.state === 'suspended') {
      this.ctx.resume().catch(() => {});
    }
    this.nextTime = this.ctx ? this.ctx.currentTime + 0.04 : 0;
  }

  stop() {
    this.enabled = false;
    if (this.ctx && this.ctx.state === 'running') {
      this.ctx.suspend().catch(() => {});
    }
  }

  feedAdpcm(adpcmBytes, sampleRate = 24000) {
    if (!this.enabled || !this.ctx) return;
    if (this.ctx.state === 'suspended') {
      this.ctx.resume().catch(() => {});
    }
    const samples = decodeImaAdpcmToFloat32(adpcmBytes);
    if (samples.length === 0) return;
    const sr = sampleRate > 0 ? sampleRate : 24000;
    const buffer = this.ctx.createBuffer(1, samples.length, sr);
    buffer.copyToChannel(samples, 0);

    const now = this.ctx.currentTime;
    if (this.nextTime < now - 0.05 || this.nextTime > now + 0.35) {
      this.nextTime = now + 0.03;
    }
    const src = this.ctx.createBufferSource();
    src.buffer = buffer;
    src.connect(this.ctx.destination);
    src.start(this.nextTime);
    this.nextTime += buffer.duration;
  }
}

// ============================================================================
// WebSocket Signal + Relay Session Engine
// ============================================================================
export class RcWebClient {
  constructor(callbacks) {
    this.cb = callbacks || {};
    this.deviceId = generateWebDeviceId();
    this.token = '';
    this.username = '';
    this.serverBaseUrl = window.location.origin;

    this.signalWs = null;
    this.signalConnected = false;
    this.lastSignalActivityMs = 0;
    this.heartbeatTimer = null;
    this.heartbeatProbeTimer = null;
    this.reconnectSignalTimer = null;
    this.signalReadyWaiters = [];
    this.heartbeatAckWaiters = [];

    this.relayWs = null;
    this.relayReadyTimer = null;
    this.cipher = null;
    this.session = null;
    this.pendingKx = null;
    this.pendingConnect = null;
    this.pingTimer = null;
    this.fpsCount = 0;
    this.fpsTimer = null;

    // File transfer tracking
    this.nextReqId = 1;
    this.nextTransferId = 1;
    this.pulls = new Map(); // transferId -> { fileName, totalSize, chunks[], receivedBytes }
    this.pushes = new Map(); // transferId -> { file, bytes, offset, totalSize, fileName, doneSent }

    this.audioPlayer = new WebAudioPlayer();
  }

  getWsBaseUrl() {
    const u = new URL(this.serverBaseUrl);
    const proto = u.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${proto}//${u.host}`;
  }

  async api(path, options = {}) {
    const headers = { 'Content-Type': 'application/json', ...(options.headers || {}) };
    if (this.token) headers.Authorization = `Bearer ${this.token}`;
    const res = await fetch(`${this.serverBaseUrl}${path}`, { ...options, headers });
    const json = await res.json().catch(() => null);
    if (!json || json.code !== 200) {
      throw new Error((json && json.msg) || `请求失败 (${res.status})`);
    }
    return json.data;
  }

  async login(serverBaseUrl, username, password) {
    this.serverBaseUrl = (serverBaseUrl || window.location.origin).replace(/\/+$/, '');
    const data = await this.api('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    });
    this.token = data.accessToken;
    this.username = data.username;
    this.connectSignal();
    return data;
  }

  restoreSession(serverBaseUrl, token, username) {
    this.serverBaseUrl = (serverBaseUrl || window.location.origin).replace(/\/+$/, '');
    this.token = token;
    this.username = username;
    this.connectSignal();
  }

  logout() {
    this.disconnectSession();
    this.closeSignal();
    this.token = '';
    this.username = '';
  }

  async fetchMyDevices() {
    return await this.api('/api/user/devices', { method: 'GET' });
  }

  async updateDeviceRemark(deviceId, remark) {
    return await this.api(`/api/user/devices/${encodeURIComponent(deviceId)}`, {
      method: 'PUT',
      body: JSON.stringify({ remark }),
    });
  }

  async unbindDevice(deviceId) {
    return await this.api(`/api/user/devices/${encodeURIComponent(deviceId)}`, {
      method: 'DELETE',
    });
  }

  connectSignal() {
    this.closeSignal(false);
    if (!this.token) return;
    const url = `${this.getWsBaseUrl()}/ws/signal?token=${encodeURIComponent(this.token)}`;
    const ws = new WebSocket(url);
    ws.binaryType = 'arraybuffer';
    this.signalWs = ws;

    ws.onopen = () => {
      if (this.signalWs !== ws) return;
      const isIOS = /iPhone|iPad|iPod/i.test(navigator.userAgent);
      const isAndroid = /Android/i.test(navigator.userAgent);
      const osName = isIOS ? 'iOS-Web' : isAndroid ? 'Android-Web' : 'Web';
      const deviceName = isIOS ? 'iPhone 网页端' : isAndroid ? 'Android 网页端' : '浏览器主控';
      this._sendSignal({
        type: 'REGISTER',
        deviceId: this.deviceId,
        deviceName,
        osName,
        localAddrs: [],
        version: '1.0.6-web',
        authToken: this.token,
      });
    };

    ws.onmessage = (ev) => {
      if (this.signalWs !== ws) return;
      try {
        const text = typeof ev.data === 'string'
          ? ev.data
          : textDecoder.decode(new Uint8Array(ev.data));
        const msg = JSON.parse(text);
        this._handleSignalMessage(msg);
      } catch {
        // Ignore malformed frame
      }
    };

    ws.onclose = () => {
      if (this.signalWs !== ws) return;
      this.signalWs = null;
      this.signalConnected = false;
      clearInterval(this.heartbeatTimer);
      clearTimeout(this.heartbeatProbeTimer);
      this._rejectPendingConnect(new Error('信令连接已断开，正在重连...'));
      this._flushHeartbeatAckWaiters(false);
      this.cb.onSignalStatus?.(false);
      if (this.token) {
        clearTimeout(this.reconnectSignalTimer);
        this.reconnectSignalTimer = setTimeout(() => this.connectSignal(), 1800);
      }
    };

    ws.onerror = () => {
      if (this.signalWs !== ws) return;
      try { ws.close(); } catch {}
    };
  }

  closeSignal(rejectWaiters = true) {
    clearTimeout(this.reconnectSignalTimer);
    clearInterval(this.heartbeatTimer);
    clearTimeout(this.heartbeatProbeTimer);
    if (this.signalWs) {
      const ws = this.signalWs;
      this.signalWs = null;
      ws.onopen = null;
      ws.onmessage = null;
      ws.onclose = null;
      ws.onerror = null;
      try { ws.close(); } catch {}
    }
    this.signalConnected = false;
    this.lastSignalActivityMs = 0;
    this._flushHeartbeatAckWaiters(false);
    if (rejectWaiters) {
      this._rejectPendingConnect(new Error('信令通道已关闭'));
      this._flushSignalReadyWaiters(new Error('信令通道已关闭'));
    }
  }

  _rejectPendingConnect(err) {
    if (!this.pendingConnect) return;
    const p = this.pendingConnect;
    this.pendingConnect = null;
    clearTimeout(p.timer);
    p.reject(err);
  }

  _flushSignalReadyWaiters(err = null) {
    const list = this.signalReadyWaiters.splice(0);
    for (const w of list) {
      clearTimeout(w.timer);
      if (err) w.reject(err);
      else w.resolve();
    }
  }

  _flushHeartbeatAckWaiters(ok) {
    const list = this.heartbeatAckWaiters.splice(0);
    for (const w of list) {
      clearTimeout(w.timer);
      w.resolve(ok);
    }
  }

  _probeHeartbeatAck(timeoutMs = 2200) {
    if (!this.signalConnected || !this.signalWs || this.signalWs.readyState !== WebSocket.OPEN) {
      return Promise.resolve(false);
    }
    const sent = this._sendSignal({
      type: 'HEARTBEAT',
      deviceId: this.deviceId,
      localAddrs: [],
    });
    if (!sent) return Promise.resolve(false);
    return new Promise((resolve) => {
      const waiter = { resolve, timer: null };
      waiter.timer = setTimeout(() => {
        const idx = this.heartbeatAckWaiters.indexOf(waiter);
        if (idx >= 0) this.heartbeatAckWaiters.splice(idx, 1);
        resolve(false);
      }, timeoutMs);
      this.heartbeatAckWaiters.push(waiter);
    });
  }

  /**
   * Called on visibilitychange / pageshow / online to instantly detect zombie sockets
   * (especially after iOS Safari / Android backgrounding or desktop sleep).
   */
  probeOrReconnectSignal() {
    if (!this.token) return;
    if (!this.signalWs || this.signalWs.readyState !== WebSocket.OPEN || !this.signalConnected) {
      this.connectSignal();
      return;
    }
    clearTimeout(this.heartbeatProbeTimer);
    this._probeHeartbeatAck(2200).then((alive) => {
      if (!alive && this.token) {
        this.connectSignal();
      }
    });
  }

  async ensureSignalReady(timeoutMs = 8000) {
    if (!this.token) {
      throw new Error('登录状态已失效，请重新登录');
    }
    const open = this.signalConnected &&
      this.signalWs &&
      this.signalWs.readyState === WebSocket.OPEN;
    if (open) {
      const ageMs = Date.now() - this.lastSignalActivityMs;
      if (ageMs <= 14000) {
        return;
      }
      // Socket may be zombie after background/sleep; verify with quick heartbeat probe
      const alive = await this._probeHeartbeatAck(2200);
      if (alive) {
        return;
      }
    }

    // Reconnect signaling cleanly and await REGISTER_ACK
    this.connectSignal();
    await new Promise((resolve, reject) => {
      if (this.signalConnected && this.signalWs?.readyState === WebSocket.OPEN) {
        resolve();
        return;
      }
      const waiter = { resolve, reject, timer: null };
      waiter.timer = setTimeout(() => {
        const idx = this.signalReadyWaiters.indexOf(waiter);
        if (idx >= 0) this.signalReadyWaiters.splice(idx, 1);
        reject(new Error('信令重连超时，请检查网络后重试'));
      }, timeoutMs);
      this.signalReadyWaiters.push(waiter);
    });
  }

  _sendSignal(obj) {
    if (!this.signalWs || this.signalWs.readyState !== WebSocket.OPEN) return false;
    try {
      this.signalWs.send(utf8Bytes(JSON.stringify(obj)));
      return true;
    } catch {
      return false;
    }
  }

  _handleSignalMessage(msg) {
    if (!msg || !msg.type) return;
    this.lastSignalActivityMs = Date.now();
    switch (msg.type) {
      case 'REGISTER_ACK':
        this.signalConnected = true;
        this._flushSignalReadyWaiters(null);
        this.cb.onSignalStatus?.(true, msg.serverImpl || '');
        clearInterval(this.heartbeatTimer);
        this.heartbeatTimer = setInterval(() => {
          if (Date.now() - this.lastSignalActivityMs > 25000) {
            // Heartbeat ACK missed -> zombie socket, force reconnect
            this.connectSignal();
            return;
          }
          this._sendSignal({
            type: 'HEARTBEAT',
            deviceId: this.deviceId,
            localAddrs: [],
          });
        }, 10000);
        break;

      case 'HEARTBEAT_ACK':
        this._flushHeartbeatAckWaiters(true);
        break;

      case 'CONNECT_RESP':
        this._handleConnectResp(msg);
        break;

      case 'SESSION_END':
        if (this.session && msg.sessionId === this.session.sessionId) {
          this.cb.onToast?.(`远端已结束会话：${msg.reason || '已断开'}`);
          this.disconnectSession(false);
        }
        break;

      case 'ERROR':
        if (this.pendingConnect) {
          this._rejectPendingConnect(new Error(msg.message || '连接被服务端拒绝'));
        } else {
          this.cb.onToast?.(msg.message || '信令错误');
        }
        break;
    }
  }

  async connectToDevice(targetDeviceId, rawCode, sameOwner = false) {
    const normTarget = normalizeDeviceId(targetDeviceId);
    if (normTarget.length !== 9) {
      throw new Error('请输入 9 位设备识别码');
    }

    this._rejectPendingConnect(new Error('已发起新的连接'));
    if (this.session) {
      this.disconnectSession(true);
      await new Promise((r) => setTimeout(r, 120));
    }

    // Auto-verify or silently rebuild signaling WebSocket before sending CONNECT_REQ
    await this.ensureSignalReady(8000);

    const sessionId = `web-${Date.now()}-${Math.floor(Math.random() * 1e6)}`;
    const kx = generateKeyExchangePair();
    const authProof = (rawCode || '').trim().length > 0
      ? buildAuthProof(sessionId, normTarget, rawCode)
      : '';

    this.pendingKx = { sessionId, secret: kx.secret, targetId: normTarget };

    return await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (this.pendingConnect && this.pendingConnect.sessionId === sessionId) {
          this.pendingConnect = null;
          reject(new Error('等待被控端响应超时，请确认对方在线'));
        }
      }, 15000);

      this.pendingConnect = {
        sessionId,
        timer,
        resolve: (val) => { clearTimeout(timer); resolve(val); },
        reject: (err) => { clearTimeout(timer); reject(err); },
      };

      const sent = this._sendSignal({
        type: 'CONNECT_REQ',
        sessionId,
        fromDeviceId: this.deviceId,
        fromDeviceName: `${this.username || 'Web'} (网页端)`,
        targetDeviceId: normTarget,
        authProof,
        controllerPublicKey: kx.publicHex,
        controllerCandidates: [],
        forceRelay: true,
        sameOwner: Boolean(sameOwner),
      });
      if (!sent) {
        this._rejectPendingConnect(new Error('信令通道未就绪，请重试'));
      }
    });
  }

  _handleConnectResp(msg) {
    if (!this.pendingConnect || msg.sessionId !== this.pendingConnect.sessionId) return;
    const pending = this.pendingConnect;
    this.pendingConnect = null;

    if (!msg.accepted) {
      pending.reject(new Error(msg.reason || '被控端拒绝连接（请检查验证码）'));
      return;
    }

    try {
      const cipher = SessionCipher.derive(
        this.pendingKx.secret,
        msg.controlledPublicKey,
        msg.sessionId,
      );
      this.cipher = cipher;
      this.session = {
        sessionId: msg.sessionId,
        peerId: msg.controlledDeviceId || this.pendingKx.targetId,
        peerName: msg.controlledDeviceName || formatDeviceId(this.pendingKx.targetId),
        width: msg.screenWidth || 1280,
        height: msg.screenHeight || 720,
        rttMs: 0,
        fps: 0,
        monitors: [],
        activeMonitor: 0,
        audioEnabled: false,
        qualityPreset: 1,
        maxFps: 60,
        peerBusy: false,
        remotePath: '',
        remoteEntries: [],
        transfers: [],
      };
      this._openRelayWebSocket(msg.sessionId, msg.relayToken);
      pending.resolve(this.session);
    } catch (e) {
      pending.reject(new Error(`密钥协商失败: ${e.message}`));
    }
  }

  _openRelayWebSocket(sessionId, relayToken) {
    clearTimeout(this.relayReadyTimer);
    const url = `${this.getWsBaseUrl()}/ws/relay?token=${encodeURIComponent(this.token)}`;
    const ws = new WebSocket(url);
    ws.binaryType = 'arraybuffer';
    this.relayWs = ws;
    let relayReady = false;

    this.relayReadyTimer = setTimeout(() => {
      if (this.relayWs === ws && !relayReady && this.session) {
        this.cb.onToast?.('中继通道建立超时，请重试');
        this.disconnectSession(true);
      }
    }, 10000);

    ws.onopen = () => {
      if (this.relayWs !== ws) return;
      const bindPkt = {
        type: 'RELAY_BIND',
        sessionId,
        deviceId: this.deviceId,
        role: 'CONTROLLER',
        relayToken,
      };
      ws.send(utf8Bytes(JSON.stringify(bindPkt)));
      this.cb.onSessionState?.('正在建立 WebSocket 中继通道...');
    };

    ws.onmessage = (ev) => {
      if (this.relayWs !== ws) return;
      const bytes = ev.data instanceof ArrayBuffer
        ? new Uint8Array(ev.data)
        : utf8Bytes(String(ev.data));

      if (!relayReady) {
        try {
          const ready = JSON.parse(textDecoder.decode(bytes));
          if (ready.type === 'RELAY_READY') {
            relayReady = true;
            clearTimeout(this.relayReadyTimer);
            this.cb.onSessionState?.('中继已连接');
            this._onRelayReady();
          }
        } catch {
          // Ignore
        }
        return;
      }

      if (!this.cipher) return;
      try {
        const plain = this.cipher.decrypt(bytes);
        const msg = decodePeerMessage(plain);
        if (msg) this._handlePeerMessage(msg);
      } catch {
        // Ignore corrupt/stale frame
      }
    };

    ws.onclose = () => {
      if (this.relayWs !== ws) return;
      clearTimeout(this.relayReadyTimer);
      if (this.session) {
        this.cb.onToast?.(relayReady ? '中继通道已断开' : '中继通道建立失败，请重试');
        this.disconnectSession(false);
      }
    };

    ws.onerror = () => {
      if (this.relayWs !== ws) return;
      try { ws.close(); } catch {}
    };
  }

  _onRelayReady() {
    // Sync initial defaults: Tile-JPEG (prefer_h264=false), 1080P, 60 FPS, hide remote cursor dot
    this.sendPeerMessage({ SetVideoCodec: { prefer_h264: false } });
    this.sendPeerMessage({ SetQuality: { preset: 'Balanced' } });
    this.sendPeerMessage({ SetFrameRate: { max_fps: 60 } });
    this.sendPeerMessage({ SetCursorOverlay: { show_dot: false } });

    clearInterval(this.pingTimer);
    this.pingTimer = setInterval(() => {
      this.sendPeerMessage({ Ping: { sent_ms: Date.now() } });
    }, 2000);

    clearInterval(this.fpsTimer);
    this.fpsCount = 0;
    this.fpsTimer = setInterval(() => {
      if (this.session) {
        this.session.fps = this.fpsCount;
        this.fpsCount = 0;
        this.cb.onSessionMeta?.(this.session);
      }
    }, 1000);
  }

  sendPeerMessage(msg) {
    if (!this.relayWs || this.relayWs.readyState !== WebSocket.OPEN || !this.cipher) {
      return false;
    }
    const plain = encodePeerMessage(msg);
    const enc = this.cipher.encrypt(1, plain);
    this.relayWs.send(enc);
    return true;
  }

  _handlePeerMessage(msg) {
    if (!this.session) return;

    if (msg.VideoFrame) {
      const f = msg.VideoFrame;
      this.session.width = f.width;
      this.session.height = f.height;
      this.fpsCount += 1;
      this.sendPeerMessage({ FrameAck: { seq: f.seq } });
      this.cb.onVideoFrame?.(f);
      return;
    }

    if (msg.VideoTiles) {
      const t = msg.VideoTiles;
      this.session.width = t.frame_width;
      this.session.height = t.frame_height;
      this.fpsCount += 1;
      this.sendPeerMessage({ FrameAck: { seq: t.seq } });
      this.cb.onVideoTiles?.(t);
      return;
    }

    if (msg.AudioFrame) {
      const a = msg.AudioFrame;
      this.audioPlayer.feedAdpcm(a.adpcm_bytes, a.sample_rate);
      return;
    }

    if (msg.Pong) {
      this.session.rttMs = Math.max(1, Date.now() - Number(msg.Pong.sent_ms || Date.now()));
      this.cb.onSessionMeta?.(this.session);
      return;
    }

    if (msg.Ping) {
      this.sendPeerMessage({ Pong: { sent_ms: msg.Ping.sent_ms } });
      return;
    }

    if (msg.MonitorList) {
      this.session.monitors = msg.MonitorList.monitors || [];
      this.session.activeMonitor = msg.MonitorList.active_index ?? 0;
      this.cb.onSessionMeta?.(this.session);
      return;
    }

    if (msg.LocalOwnerActive) {
      this.session.peerBusy = Boolean(msg.LocalOwnerActive.active);
      this.cb.onSessionMeta?.(this.session);
      return;
    }

    if (msg.ClipboardText) {
      this.cb.onRemoteClipboard?.(msg.ClipboardText.text || '');
      return;
    }

    if (msg.FileListResp) {
      const r = msg.FileListResp;
      this.session.remotePath = r.path || '';
      this.session.remoteEntries = r.entries || [];
      this.cb.onFileList?.(r);
      return;
    }

    if (msg.FileTransferReady) {
      this._handleFileTransferReady(msg.FileTransferReady);
      return;
    }

    if (msg.FileChunk) {
      this._handleIncomingFileChunk(msg.FileChunk);
      return;
    }

    if (msg.FileChunkAck) {
      this._handleFileChunkAck(msg.FileChunkAck);
      return;
    }

    if (msg.FileTransferDone) {
      this._handleIncomingFileDone(msg.FileTransferDone);
      return;
    }

    if (msg.FileTransferResult) {
      const r = msg.FileTransferResult;
      this._updateTransferUi(r.transfer_id, {
        status: r.ok ? 'completed' : 'failed',
        error: r.ok ? null : r.message,
      });
      this.pushes.delete(r.transfer_id);
      this.cb.onToast?.(r.ok ? `文件传输完成：${r.message || '成功'}` : `文件传输失败：${r.message}`);
      return;
    }

    if (msg.FileTransferCancel) {
      const c = msg.FileTransferCancel;
      this.pulls.delete(c.transfer_id);
      this.pushes.delete(c.transfer_id);
      this._updateTransferUi(c.transfer_id, { status: 'failed', error: c.reason });
      return;
    }

    if (msg.CloseSession) {
      this.cb.onToast?.(`远端已断开：${msg.CloseSession.reason || '会话结束'}`);
      this.disconnectSession(false);
    }
  }

  // ---- Input & Control APIs ----
  sendPointerMove(nx, ny) {
    this.sendPeerMessage({ PointerMove: { norm_x: nx, norm_y: ny } });
  }

  sendPointerButton(nx, ny, button, pressed) {
    this.sendPeerMessage({ PointerButton: { norm_x: nx, norm_y: ny, button, pressed } });
  }

  sendClick(nx, ny, button = 0) {
    this.sendPointerButton(nx, ny, button, true);
    this.sendPointerButton(nx, ny, button, false);
  }

  sendDoubleClick(nx, ny) {
    this.sendClick(nx, ny, 0);
    setTimeout(() => this.sendClick(nx, ny, 0), 55);
  }

  sendWheel(deltaY) {
    this.sendPeerMessage({ PointerWheel: { delta_y: deltaY } });
  }

  sendKeyAction(vkCode, pressed) {
    this.sendPeerMessage({ KeyAction: { vk_code: vkCode, pressed } });
  }

  sendKeyTap(vkCode) {
    this.sendKeyAction(vkCode, true);
    this.sendKeyAction(vkCode, false);
  }

  sendCombo(modVks, mainVk) {
    for (const m of modVks) this.sendKeyAction(m, true);
    if (mainVk != null) {
      this.sendKeyAction(mainVk, true);
      this.sendKeyAction(mainVk, false);
    }
    for (let i = modVks.length - 1; i >= 0; i--) {
      this.sendKeyAction(modVks[i], false);
    }
  }

  sendTextInput(text) {
    if (!text) return;
    this.sendPeerMessage({ TextInput: { text } });
  }

  sendCtrlAltDel() {
    this.sendPeerMessage('SendCtrlAltDel');
  }

  sendLockScreen() {
    this.sendPeerMessage('LockScreen');
  }

  setQuality(presetIndex) {
    const opt = QUALITY_PRESETS.find((p) => p.index === presetIndex) || QUALITY_PRESETS[1];
    if (this.session) this.session.qualityPreset = opt.index;
    this.sendPeerMessage({ SetQuality: { preset: opt.id } });
    this.cb.onSessionMeta?.(this.session);
  }

  setFrameRate(maxFps) {
    if (this.session) this.session.maxFps = maxFps;
    this.sendPeerMessage({ SetFrameRate: { max_fps: maxFps } });
    this.cb.onSessionMeta?.(this.session);
  }

  setCursorOverlay(showDot) {
    this.sendPeerMessage({ SetCursorOverlay: { show_dot: Boolean(showDot) } });
  }

  setMonitor(monitorIndex) {
    if (this.session) this.session.activeMonitor = monitorIndex;
    this.sendPeerMessage({ SetMonitor: { monitor_index: monitorIndex } });
    this.cb.onSessionMeta?.(this.session);
  }

  setAudioEnabled(enabled) {
    if (this.session) this.session.audioEnabled = Boolean(enabled);
    if (enabled) this.audioPlayer.start();
    else this.audioPlayer.stop();
    this.sendPeerMessage({ SetAudioEnabled: { enabled: Boolean(enabled) } });
    this.cb.onSessionMeta?.(this.session);
  }

  pushClipboardText(text) {
    if (!text) return;
    this.sendPeerMessage({ ClipboardText: { seq: Date.now() & 0x7fffffff, text } });
  }

  // ---- File Transfer APIs ----
  listRemoteDir(path = '') {
    const reqId = this.nextReqId++;
    this.sendPeerMessage({ FileListReq: { req_id: reqId, path } });
  }

  downloadRemoteFile(remotePath, fileName) {
    const tid = this.nextTransferId++;
    this.pulls.set(tid, {
      fileName: fileName || remotePath.split(/[\\/]/).pop() || 'download.bin',
      totalSize: 0,
      chunks: [],
      receivedBytes: 0,
    });
    this._upsertTransferUi({
      transferId: tid,
      direction: 'download',
      fileName: fileName || '文件',
      totalBytes: 0,
      transferredBytes: 0,
      status: 'in_progress',
      error: null,
    });
    this.sendPeerMessage({
      FilePullReq: { transfer_id: tid, remote_path: remotePath, resume_offset: 0 },
    });
  }

  async uploadFileToRemote(file, remoteDir) {
    const tid = this.nextTransferId++;
    const buf = new Uint8Array(await file.arrayBuffer());
    this.pushes.set(tid, {
      bytes: buf,
      offset: 0,
      totalSize: buf.length,
      fileName: file.name,
      doneSent: false,
    });
    this._upsertTransferUi({
      transferId: tid,
      direction: 'upload',
      fileName: file.name,
      totalBytes: buf.length,
      transferredBytes: 0,
      status: 'in_progress',
      error: null,
    });
    this.sendPeerMessage({
      FilePushStart: {
        transfer_id: tid,
        remote_dir: remoteDir || '',
        file_name: file.name,
        total_size: buf.length,
        is_clipboard_stage: false,
        clipboard_batch_seq: null,
      },
    });
  }

  _handleFileTransferReady(ready) {
    const tid = ready.transfer_id;
    if (ready.error) {
      this.pulls.delete(tid);
      this.pushes.delete(tid);
      this._updateTransferUi(tid, { status: 'failed', error: ready.error });
      this.cb.onToast?.(`文件传输失败：${ready.error}`);
      return;
    }

    const pull = this.pulls.get(tid);
    if (pull) {
      pull.fileName = ready.file_name || pull.fileName;
      pull.totalSize = Number(ready.total_size || 0);
      this._updateTransferUi(tid, { fileName: pull.fileName, totalBytes: pull.totalSize });
      return;
    }

    const push = this.pushes.get(tid);
    if (push) {
      push.offset = Number(ready.resume_offset || 0);
      this._sendNextPushChunks(tid);
    }
  }

  _sendNextPushChunks(tid) {
    const push = this.pushes.get(tid);
    if (!push || push.doneSent) return;
    const CHUNK_SIZE = 64 * 1024;
    if (push.offset >= push.totalSize) {
      push.doneSent = true;
      const hashHex = bytesToHex(sha256(push.bytes));
      this.sendPeerMessage({
        FileTransferDone: {
          transfer_id: tid,
          sha256: hashHex,
          total_size: push.totalSize,
        },
      });
      this._updateTransferUi(tid, { transferredBytes: push.totalSize });
      return;
    }
    const end = Math.min(push.totalSize, push.offset + CHUNK_SIZE);
    const slice = push.bytes.subarray(push.offset, end);
    const sendOff = push.offset;
    push.offset = end;
    this.sendPeerMessage({
      FileChunk: { transfer_id: tid, offset: sendOff, data: slice },
    });
    this._updateTransferUi(tid, { transferredBytes: push.offset });
  }

  _handleFileChunkAck(ack) {
    const push = this.pushes.get(ack.transfer_id);
    if (!push) return;
    this._sendNextPushChunks(ack.transfer_id);
  }

  _handleIncomingFileChunk(chunk) {
    const pull = this.pulls.get(chunk.transfer_id);
    if (!pull) return;
    const copy = new Uint8Array(chunk.data);
    pull.chunks.push(copy);
    pull.receivedBytes += copy.length;
    this.sendPeerMessage({
      FileChunkAck: { transfer_id: chunk.transfer_id, next_offset: pull.receivedBytes },
    });
    this._updateTransferUi(chunk.transfer_id, { transferredBytes: pull.receivedBytes });
  }

  _handleIncomingFileDone(done) {
    const pull = this.pulls.get(done.transfer_id);
    if (!pull) return;
    this.pulls.delete(done.transfer_id);
    const blob = new Blob(pull.chunks, { type: 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = pull.fileName;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);

    this.sendPeerMessage({
      FileTransferResult: {
        transfer_id: done.transfer_id,
        ok: true,
        message: '已保存到浏览器下载',
      },
    });
    this._updateTransferUi(done.transfer_id, {
      status: 'completed',
      transferredBytes: pull.receivedBytes,
    });
    this.cb.onToast?.(`已下载：${pull.fileName}`);
  }

  _upsertTransferUi(item) {
    if (!this.session) return;
    this.session.transfers = [item, ...this.session.transfers.slice(0, 19)];
    this.cb.onTransfersChanged?.(this.session.transfers);
  }

  _updateTransferUi(tid, patch) {
    if (!this.session) return;
    const idx = this.session.transfers.findIndex((t) => t.transferId === tid);
    if (idx >= 0) {
      this.session.transfers[idx] = { ...this.session.transfers[idx], ...patch };
      this.cb.onTransfersChanged?.(this.session.transfers);
    }
  }

  disconnectSession(notifyRemote = true) {
    clearTimeout(this.relayReadyTimer);
    clearInterval(this.pingTimer);
    clearInterval(this.fpsTimer);
    this.audioPlayer.stop();

    const ws = this.relayWs;
    const activeSession = this.session;
    const activeCipher = this.cipher;

    this.relayWs = null;
    this.session = null;
    this.cipher = null;
    this.pulls.clear();
    this.pushes.clear();

    if (ws) {
      ws.onopen = null;
      ws.onmessage = null;
      ws.onclose = null;
      ws.onerror = null;
    }

    if (notifyRemote && activeSession) {
      if (ws && ws.readyState === WebSocket.OPEN && activeCipher) {
        try {
          const plain = encodePeerMessage({ CloseSession: { reason: '用户主动断开' } });
          ws.send(activeCipher.encrypt(1, plain));
        } catch {
          // Ignore flush error
        }
      }
      this._sendSignal({
        type: 'SESSION_END',
        sessionId: activeSession.sessionId,
        reason: 'USER_DISCONNECT',
      });
      if (ws) {
        // Give the WebSocket bridge ~80ms to flush CloseSession before closing TCP
        setTimeout(() => {
          try { ws.close(); } catch {}
        }, 80);
      }
    } else if (ws) {
      try { ws.close(); } catch {}
    }

    if (activeSession != null) {
      this.cb.onSessionClosed?.();
    }
  }
}
