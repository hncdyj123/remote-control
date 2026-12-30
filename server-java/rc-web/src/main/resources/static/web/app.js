import {
  QUALITY_PRESETS,
  RcWebClient,
  formatDeviceId,
  normalizeDeviceId,
} from './protocol.js';
import {
  ALPHA_KEYS,
  EDITABLE_CATEGORIES,
  FILTER_CATEGORIES,
  FN_KEYS,
  KEY_TO_VK,
  MODIFIERS,
  NAV_KEYS,
  NUMSYM_KEYS,
  PRESET_TEMPLATES,
  defaultShortcuts,
  domEventToWinVk,
  executeShortcut,
  formatFormula,
  formatStep,
  loadShortcuts,
  saveShortcuts,
} from './shortcuts.js';

const $ = (id) => document.getElementById(id);

const AUTH_STORAGE_KEY = 'rc_web_auth_v1';
const THEME_STORAGE_KEY = 'rc_web_theme_v1';
const IME_SENTINEL = '\u200B';

const ui = {
  tab: 'assist',
  devices: [],
  shortcuts: loadShortcuts(),
  activeCat: '全部',
  shortcutOpen: false,
  hudVisible: true,
  touchMode: 'trackpad', // 'trackpad' | 'direct'
  dragLock: false,
  imeOpen: false,
  imeResetting: false,
  stickyMods: { Ctrl: false, Alt: false, Shift: false, Win: false },
  cursorX: 0.5,
  cursorY: 0.5,
  zoom: 1.0,
  panX: 0,
  panY: 0,
  remoteW: 1280,
  remoteH: 720,
  lastMoveMs: 0,
  mouseWheelOpen: false,
  dockMoreOpen: false,
  connecting: false,
  lastUiTapMs: 0,
  feedbackTimer: null,
  toastTimer: null,
  sheetType: null,
  fileSheetOpen: false,
};

let canvasCtx = null;
let drawChain = Promise.resolve();

const client = new RcWebClient({
  onSignalStatus: (online, serverImpl) => {
    $('signalDot').className = online ? 'dot online' : 'dot';
    $('signalText').textContent = online
      ? `信令在线${serverImpl ? ` (${serverImpl})` : ''}`
      : '重连中...';
    if (online) refreshDevices();
  },
  onToast: (msg) => showToast(msg),
  onSessionState: (text) => showFeedback(text),
  onSessionMeta: (sess) => updateViewerHud(sess),
  onVideoFrame: (f) => enqueueFullFrame(f),
  onVideoTiles: (t) => enqueueTileFrame(t),
  onRemoteClipboard: (text) => handleRemoteClipboard(text),
  onFileList: () => {
    if (ui.fileSheetOpen) renderFileSheet();
  },
  onTransfersChanged: () => {
    if (ui.fileSheetOpen) renderFileSheet();
  },
  onSessionClosed: () => exitViewer(),
});

// ============================================================================
// Theme & PWA Detection
// ============================================================================
function syncThemeColorMeta(forceColor = null) {
  const isDark = document.documentElement.getAttribute('data-theme') === 'dark';
  const color = forceColor || (isDark ? '#141418' : '#FFFFFF');
  const meta = $('themeColorMeta');
  if (meta) meta.setAttribute('content', color);
  // Keep html/body background synced so iOS 26 Safari status bar never tints light over dark viewer
  document.documentElement.style.backgroundColor = color;
  document.body.style.backgroundColor = color;
}

function applyTheme(mode) {
  localStorage.setItem(THEME_STORAGE_KEY, mode);
  const dark = mode === 'dark' ||
    (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
  if (!client.session) syncThemeColorMeta();
  document.querySelectorAll('#themeSeg button').forEach((b) => {
    b.classList.toggle('active', b.dataset.theme === mode);
  });
}

function initPwaTip() {
  const isIOS = /iPhone|iPad|iPod/i.test(navigator.userAgent);
  const isStandalone = window.matchMedia('(display-mode: standalone)').matches ||
    window.navigator.standalone === true;
  if (isIOS && !isStandalone) {
    $('iosPwaTip').classList.remove('hidden');
  }
}

// ============================================================================
// Toast & Floating Feedback Pill
// ============================================================================
function showToast(msg) {
  const el = $('toastEl');
  el.textContent = msg;
  el.classList.remove('hidden');
  clearTimeout(ui.toastTimer);
  ui.toastTimer = setTimeout(() => el.classList.add('hidden'), 2400);
}

function showFeedback(text) {
  const pill = $('feedbackPill');
  $('feedbackText').textContent = text;
  pill.classList.remove('hidden');
  clearTimeout(ui.feedbackTimer);
  ui.feedbackTimer = setTimeout(() => pill.classList.add('hidden'), 1350);
}

// ============================================================================
// Auth & Home Navigation
// ============================================================================
async function doLogin() {
  const username = $('loginUsername').value.trim();
  const password = $('loginPassword').value;
  const customUrl = $('loginServerUrl').value.trim();
  const baseUrl = customUrl || window.location.origin;

  if (!username || !password) {
    $('loginErr').textContent = '请输入用户名和密码';
    return;
  }
  $('loginErr').textContent = '';
  $('btnLogin').disabled = true;
  $('btnLogin').textContent = '登录中...';

  try {
    const data = await client.login(baseUrl, username, password);
    localStorage.setItem(AUTH_STORAGE_KEY, JSON.stringify({
      serverBaseUrl: baseUrl,
      token: data.accessToken,
      username: data.username,
    }));
    enterHome();
  } catch (e) {
    $('loginErr').textContent = e.message || '登录失败';
  } finally {
    $('btnLogin').disabled = false;
    $('btnLogin').textContent = '登录';
  }
}

function enterHome() {
  $('loginView').classList.add('hidden');
  $('viewerView').classList.add('hidden');
  $('homeView').classList.remove('hidden');
  $('setUsername').textContent = client.username || '-';
  $('setDeviceId').textContent = formatDeviceId(client.deviceId);
  $('setServerUrl').textContent = client.serverBaseUrl;
  refreshDevices();
}

function doLogout() {
  localStorage.removeItem(AUTH_STORAGE_KEY);
  client.logout();
  $('homeView').classList.add('hidden');
  $('viewerView').classList.add('hidden');
  $('loginView').classList.remove('hidden');
  $('loginPassword').value = '';
}

async function refreshDevices() {
  if (!client.token) return;
  try {
    const list = await client.fetchMyDevices();
    ui.devices = Array.isArray(list) ? list : [];
    renderDeviceLists();
  } catch (e) {
    if (String(e.message || '').includes('401') || String(e.message || '').includes('过期')) {
      showToast('登录已过期，请重新登录');
      doLogout();
    }
  }
}

function renderDeviceLists() {
  const onlineOnly = ui.devices.filter((d) => d.online && d.deviceId !== client.deviceId);
  const quickBox = $('quickOnlineList');
  if (onlineOnly.length === 0) {
    quickBox.innerHTML = '<div style="color:var(--text-2);font-size:13px;padding:8px 0">暂无其他在线设备，可直接在上方输入 9 位识别码连接。</div>';
  } else {
    quickBox.innerHTML = '';
    onlineOnly.forEach((d) => quickBox.appendChild(buildDeviceRow(d, false)));
  }

  const allBox = $('accountDevicesList');
  const others = ui.devices.filter((d) => d.deviceId !== client.deviceId);
  if (others.length === 0) {
    allBox.innerHTML = '<div style="color:var(--text-2);font-size:13px;padding:8px 0">当前账号名下暂无绑定设备。</div>';
  } else {
    allBox.innerHTML = '';
    others.forEach((d) => allBox.appendChild(buildDeviceRow(d, true)));
  }
}

function buildDeviceRow(d, showManage) {
  const row = document.createElement('div');
  row.className = 'device-item';
  const name = (d.remark || d.deviceName || formatDeviceId(d.deviceId)).trim();
  const meta = document.createElement('div');
  meta.className = 'dev-meta';
  meta.innerHTML = `
    <div class="dev-name">
      <span class="dot ${d.online ? 'online' : ''}"></span>
      <span>${escapeHtml(name)}</span>
    </div>
    <div class="dev-sub">${escapeHtml(formatDeviceId(d.deviceId))} · ${escapeHtml(d.osName || 'PC')} · ${d.online ? '在线' : '离线'}</div>
  `;

  const acts = document.createElement('div');
  acts.className = 'dev-actions';

  const connBtn = document.createElement('button');
  connBtn.className = 'btn-pill-accent';
  connBtn.textContent = '连接';
  connBtn.disabled = !d.online;
  connBtn.onclick = () => openQuickConnectPrompt(d);
  acts.appendChild(connBtn);

  if (showManage) {
    const editBtn = document.createElement('button');
    editBtn.className = 'btn-icon-sm';
    editBtn.innerHTML = '<svg viewBox="0 0 24 24"><path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z"/></svg>';
    editBtn.title = '修改备注';
    editBtn.onclick = async () => {
      const next = window.prompt('修改设备备注', d.remark || '');
      if (next == null) return;
      try {
        await client.updateDeviceRemark(d.deviceId, next.trim());
        showToast('备注已更新');
        refreshDevices();
      } catch (e) {
        showToast(e.message || '修改失败');
      }
    };
    const delBtn = document.createElement('button');
    delBtn.className = 'btn-icon-sm';
    delBtn.innerHTML = '<svg viewBox="0 0 24 24"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/></svg>';
    delBtn.title = '解绑设备';
    delBtn.onclick = async () => {
      if (!window.confirm(`确定解绑设备「${name}」？`)) return;
      try {
        await client.unbindDevice(d.deviceId);
        showToast('设备已解绑');
        refreshDevices();
      } catch (e) {
        showToast(e.message || '解绑失败');
      }
    };
    acts.append(editBtn, delBtn);
  }

  row.append(meta, acts);
  return row;
}

async function openQuickConnectPrompt(d) {
  if (ui.connecting) {
    showToast('正在发起连接，请稍候...');
    return;
  }
  ui.connecting = true;
  // Try same-owner passwordless first; if rejected, prompt for code
  showToast(`正在连接 ${d.remark || d.deviceName || d.deviceId}...`);
  try {
    await startRemoteSession(d.deviceId, '', true);
  } catch (e) {
    const msg = String(e.message || '');
    if (msg.includes('验证码') || msg.includes('免密') || msg.includes('密码')) {
      ui.connecting = false;
      openCodeInputSheet(d);
      return;
    }
    showToast(msg || '连接失败');
  } finally {
    ui.connecting = false;
  }
}

function openCodeInputSheet(d) {
  const name = (d.remark || d.deviceName || formatDeviceId(d.deviceId)).trim();
  openSheet('connect_code', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="ccCancel" class="sheet-nav-btn" type="button">取消</button>
        <h4>连接 ${escapeHtml(name)}</h4>
        <button id="ccGo" class="sheet-nav-btn primary" type="button">连接</button>
      </div>
      <div class="sheet-body">
        <div class="sheet-sec">请输入该设备的一次性验证码或长期密码</div>
        <div class="sheet-group-card">
          <div class="sheet-form-row">
            <span>验证码</span>
            <input id="ccInput" type="password" placeholder="请输入验证码" autocomplete="off">
          </div>
        </div>
        <div id="ccErr" class="err-text"></div>
      </div>
    `;
    const inp = sheet.querySelector('#ccInput');
    const goBtn = sheet.querySelector('#ccGo');
    const errEl = sheet.querySelector('#ccErr');
    sheet.querySelector('#ccCancel').onclick = () => closeSheet();
    const submit = async () => {
      const code = inp.value.trim();
      if (!code || ui.connecting) return;
      ui.connecting = true;
      goBtn.disabled = true;
      goBtn.textContent = '连接中...';
      errEl.textContent = '';
      try {
        await startRemoteSession(d.deviceId, code, true);
        closeSheet();
      } catch (e) {
        errEl.textContent = e.message || '连接失败';
      } finally {
        ui.connecting = false;
        goBtn.disabled = false;
        goBtn.textContent = '连接';
      }
    };
    goBtn.onclick = submit;
    inp.onkeydown = (ev) => { if (ev.key === 'Enter') submit(); };
    setTimeout(() => inp.focus(), 60);
  });
}

function openDisconnectConfirmSheet() {
  openSheet('disconnect_confirm', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="dcCancel" class="sheet-nav-btn" type="button">取消</button>
        <h4>断开远程控制</h4>
        <span style="width:44px"></span>
      </div>
      <div class="sheet-body">
        <p style="margin:4px 0 16px;font-size:13.5px;color:rgba(235,235,245,0.78);text-align:center">确定结束当前远程控制会话并返回主界面？</p>
        <button id="dcOk" class="btn-primary" style="background:var(--danger)" type="button">确定断开</button>
      </div>
    `;
    sheet.querySelector('#dcCancel').onclick = () => closeSheet();
    sheet.querySelector('#dcOk').onclick = () => {
      closeSheet();
      client.disconnectSession(true);
    };
  });
}

async function startRemoteSession(targetId, code, sameOwner = false) {
  const sess = await client.connectToDevice(targetId, code, sameOwner);
  enterViewer(sess);
}

// ============================================================================
// Remote Viewer & Canvas Rendering
// ============================================================================
function enterViewer(sess) {
  $('homeView').classList.add('hidden');
  $('viewerView').classList.remove('hidden');
  syncThemeColorMeta('#000000');
  ui.remoteW = sess.width || 1280;
  ui.remoteH = sess.height || 720;
  ui.zoom = 1.0;
  ui.panX = 0;
  ui.panY = 0;
  ui.cursorX = 0.5;
  ui.cursorY = 0.5;
  ui.hudVisible = true;
  ui.dragLock = false;
  ui.shortcutOpen = false;
  ui.mouseWheelOpen = false;
  ui.dockMoreOpen = false;
  resetStickyMods(false);

  const canvas = $('remoteCanvas');
  canvas.width = ui.remoteW;
  canvas.height = ui.remoteH;
  canvasCtx = canvas.getContext('2d', { alpha: false });
  canvasCtx.fillStyle = '#000';
  canvasCtx.fillRect(0, 0, canvas.width, canvas.height);

  layoutCanvas();
  updateViewerHud(sess);
  syncDockUi();
  renderShortcutStrip();
}

function exitViewer() {
  closeSheet();
  closeIme();
  resetStickyMods(false);
  ui.dockMoreOpen = false;
  $('viewerView').classList.add('hidden');
  $('homeView').classList.remove('hidden');
  syncThemeColorMeta();
  refreshDevices();
}

function updateViewerHud(sess) {
  if (!sess) return;
  $('hudPeerName').textContent = sess.peerName || formatDeviceId(sess.peerId);
  $('hudMetrics').textContent = `${sess.rttMs || '--'}ms · ${sess.fps || 0}F`;
  const qOpt = QUALITY_PRESETS.find((q) => q.index === sess.qualityPreset) || QUALITY_PRESETS[1];
  $('btnHudQuality').textContent = qOpt.short;

  const monBtn = $('btnHudMonitor');
  if (sess.monitors && sess.monitors.length > 1) {
    monBtn.classList.remove('hidden');
    monBtn.textContent = sess.activeMonitor < 0
      ? `全屏(${sess.monitors.length})`
      : `屏${sess.activeMonitor + 1}`;
  } else {
    monBtn.classList.add('hidden');
  }

  const audioBtn = $('btnHudAudio');
  audioBtn.textContent = sess.audioEnabled ? '🔊' : '🔇';
  audioBtn.classList.toggle('active', Boolean(sess.audioEnabled));

  $('peerBusyBanner').classList.toggle('hidden', !sess.peerBusy);
}

function getFittedRect() {
  const stage = $('canvasStage');
  const vw = stage.clientWidth || window.innerWidth;
  const vh = stage.clientHeight || window.innerHeight;
  const rw = ui.remoteW || 1280;
  const rh = ui.remoteH || 720;
  const scale = Math.min(vw / rw, vh / rh);
  const w = rw * scale;
  const h = rh * scale;
  return {
    vw, vh, scale,
    x: (vw - w) * 0.5,
    y: (vh - h) * 0.5,
    w, h,
  };
}

function getTransformedRect() {
  const base = getFittedRect();
  const w = base.w * ui.zoom;
  const h = base.h * ui.zoom;
  const cx = base.vw * 0.5 + ui.panX;
  const cy = base.vh * 0.5 + ui.panY;
  return {
    x: cx - w * 0.5,
    y: cy - h * 0.5,
    w, h,
    vw: base.vw,
    vh: base.vh,
  };
}

function clampPan() {
  if (ui.zoom <= 1.01) {
    ui.panX = 0;
    ui.panY = 0;
    return;
  }
  const base = getFittedRect();
  const maxDx = Math.max(0, (base.w * ui.zoom - base.vw) * 0.5 + 48);
  const maxDy = Math.max(0, (base.h * ui.zoom - base.vh) * 0.5 + 48);
  ui.panX = Math.max(-maxDx, Math.min(maxDx, ui.panX));
  ui.panY = Math.max(-maxDy, Math.min(maxDy, ui.panY));
}

function layoutCanvas() {
  const canvas = $('remoteCanvas');
  const rect = getTransformedRect();
  canvas.style.width = `${rect.w}px`;
  canvas.style.height = `${rect.h}px`;
  canvas.style.transform = `translate3d(${rect.x}px, ${rect.y}px, 0)`;

  const cur = $('virtualCursor');
  if (ui.touchMode === 'trackpad') {
    cur.classList.remove('hidden');
    cur.style.left = `${rect.x + ui.cursorX * rect.w}px`;
    cur.style.top = `${rect.y + ui.cursorY * rect.h}px`;
  } else {
    cur.classList.add('hidden');
  }

  const zBtn = $('btnHudZoom');
  if (zBtn) {
    if (ui.zoom > 1.04) {
      zBtn.classList.remove('hidden');
      zBtn.textContent = `${ui.zoom.toFixed(1)}×`;
    } else {
      zBtn.classList.add('hidden');
    }
  }
}

function enqueueFullFrame(f) {
  const blob = new Blob([f.jpeg_bytes], { type: 'image/jpeg' });
  drawChain = drawChain.then(async () => {
    if (!canvasCtx) return;
    try {
      const bmp = await createImageBitmap(blob);
      const canvas = $('remoteCanvas');
      if (canvas.width !== f.width || canvas.height !== f.height) {
        canvas.width = f.width;
        canvas.height = f.height;
        ui.remoteW = f.width;
        ui.remoteH = f.height;
        layoutCanvas();
      }
      canvasCtx.drawImage(bmp, 0, 0, f.width, f.height);
      bmp.close();
    } catch {
      // Skip corrupt JPEG
    }
  });
}

function enqueueTileFrame(t) {
  const blobs = t.tiles.map((tile) => ({
    x: tile.x,
    y: tile.y,
    w: tile.w,
    h: tile.h,
    blob: new Blob([tile.jpeg_bytes], { type: 'image/jpeg' }),
  }));
  drawChain = drawChain.then(async () => {
    if (!canvasCtx) return;
    try {
      const bitmaps = await Promise.all(blobs.map((b) => createImageBitmap(b.blob)));
      const canvas = $('remoteCanvas');
      if (canvas.width !== t.frame_width || canvas.height !== t.frame_height) {
        canvas.width = t.frame_width;
        canvas.height = t.frame_height;
        ui.remoteW = t.frame_width;
        ui.remoteH = t.frame_height;
        layoutCanvas();
      }
      for (let i = 0; i < bitmaps.length; i++) {
        const b = blobs[i];
        canvasCtx.drawImage(bitmaps[i], b.x, b.y, b.w, b.h);
        bitmaps[i].close();
      }
    } catch {
      // Skip corrupt tile
    }
  });
}

function screenToNorm(clientX, clientY) {
  const rect = getTransformedRect();
  const nx = Math.max(0, Math.min(1, (clientX - rect.x) / Math.max(1, rect.w)));
  const ny = Math.max(0, Math.min(1, (clientY - rect.y) / Math.max(1, rect.h)));
  return { nx, ny };
}

function throttledMove(nx, ny, force = false) {
  const now = performance.now();
  if (force || now - ui.lastMoveMs >= 14) {
    ui.lastMoveMs = now;
    client.sendPointerMove(nx, ny);
  }
}

// ============================================================================
// Touch & Desktop Pointer / Keyboard Input
// ============================================================================
function initCanvasInteractions() {
  const stage = $('canvasStage');
  const viewerEl = $('viewerView');

  // Block iOS Safari proprietary pinch-zoom on the viewer UI
  ['gesturestart', 'gesturechange', 'gestureend'].forEach((evtName) => {
    viewerEl.addEventListener(evtName, (ev) => {
      if (client.session) ev.preventDefault();
    }, { passive: false });
  });

  // Prevent Safari edge-swipe back/forward & pull-to-refresh on the viewer root
  viewerEl.addEventListener('touchmove', (ev) => {
    if (!client.session) return;
    if (ev.target === stage || ev.target === $('remoteCanvas') || ev.target === viewerEl) {
      ev.preventDefault();
    }
  }, { passive: false });

  // Keep viewport pinned at (0, 0) when iOS Safari keyboard/bars resize visualViewport
  if (window.visualViewport) {
    const onVpChange = () => {
      if (client.session) {
        window.scrollTo(0, 0);
        layoutCanvas();
      }
    };
    window.visualViewport.addEventListener('resize', onVpChange);
    window.visualViewport.addEventListener('scroll', onVpChange);
  }

  // --- Touch gestures (Mobile Safari / Android Chrome) ---
  let activeTouches = new Map();
  let maxTouchCount = 0;
  let moved = false;
  let ignoreTap = false;
  let touchStartX = 0;
  let touchStartY = 0;
  let lastSingleX = 0;
  let lastSingleY = 0;
  let lastTapMs = 0;
  let pinchStartDist = 0;
  let pinchStartZoom = 1;
  let pinchStartMid = { x: 0, y: 0 };
  let pinchStartPan = { x: 0, y: 0 };
  let lastTwoFingerY = 0;
  let wheelAccum = 0;
  let directDragging = false;
  let panningCanvas = false;

  stage.addEventListener('touchstart', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    if (ui.mouseWheelOpen) toggleMouseWheel(false);
    if (ui.dockMoreOpen) { ui.dockMoreOpen = false; syncDockUi(); }

    // Guard against accidental clicks when brushing iOS bottom Home-Indicator / Safari bar
    const vh = window.visualViewport ? window.visualViewport.height : window.innerHeight;
    const firstTouch = ev.touches[0];
    const inBottomGuard = firstTouch && (vh - firstTouch.clientY < 16);
    const recentUiTap = (Date.now() - ui.lastUiTapMs) < 200;
    ignoreTap = Boolean(inBottomGuard || recentUiTap);

    for (const t of ev.changedTouches) {
      activeTouches.set(t.identifier, { x: t.clientX, y: t.clientY });
    }
    maxTouchCount = Math.max(maxTouchCount, activeTouches.size);

    if (activeTouches.size === 1) {
      const t = ev.touches[0];
      touchStartX = t.clientX;
      touchStartY = t.clientY;
      lastSingleX = t.clientX;
      lastSingleY = t.clientY;
      moved = false;
      panningCanvas = false;
      directDragging = false;
      // Do NOT send left-mouse-down on touchstart! Wait for gesture intent
      // so zooming/panning never turns into accidental text selection.
    } else if (activeTouches.size === 2) {
      if (directDragging) {
        client.sendPointerButton(ui.cursorX, ui.cursorY, 0, false);
        directDragging = false;
      }
      panningCanvas = false;
      const [a, b] = Array.from(activeTouches.values());
      pinchStartDist = Math.hypot(b.x - a.x, b.y - a.y);
      pinchStartZoom = ui.zoom;
      pinchStartMid = { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 };
      pinchStartPan = { x: ui.panX, y: ui.panY };
      lastTwoFingerY = pinchStartMid.y;
      wheelAccum = 0;
    }
  }, { passive: false });

  stage.addEventListener('touchmove', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    for (const t of ev.changedTouches) {
      if (activeTouches.has(t.identifier)) {
        activeTouches.set(t.identifier, { x: t.clientX, y: t.clientY });
      }
    }

    if (activeTouches.size === 1 && maxTouchCount === 1) {
      const t = ev.touches[0];
      const dx = t.clientX - lastSingleX;
      const dy = t.clientY - lastSingleY;
      const totalDist = Math.hypot(t.clientX - touchStartX, t.clientY - touchStartY);
      if (totalDist > 6) moved = true;
      lastSingleX = t.clientX;
      lastSingleY = t.clientY;

      if (ui.touchMode === 'trackpad') {
        const rect = getTransformedRect();
        const gain = 1.35 / Math.max(1, ui.zoom);
        ui.cursorX = Math.max(0, Math.min(1, ui.cursorX + (dx * gain) / Math.max(200, rect.w / ui.zoom)));
        ui.cursorY = Math.max(0, Math.min(1, ui.cursorY + (dy * gain) / Math.max(200, rect.h / ui.zoom)));
        layoutCanvas();
        throttledMove(ui.cursorX, ui.cursorY);
      } else if (ui.zoom > 1.04 && !ui.dragLock) {
        // Zoomed direct-touch mode: 1-finger drag pans the zoomed viewport smoothly (no accidental selection!)
        if (moved) {
          panningCanvas = true;
          ui.panX += dx;
          ui.panY += dy;
          clampPan();
          layoutCanvas();
        }
      } else if (!ignoreTap) {
        // 1x direct-touch (or drag-lock active): begin mouse drag only after clear movement
        const { nx, ny } = screenToNorm(t.clientX, t.clientY);
        ui.cursorX = nx;
        ui.cursorY = ny;
        if (ui.dragLock) {
          throttledMove(nx, ny);
        } else if (!directDragging && moved) {
          const startNorm = screenToNorm(touchStartX, touchStartY);
          client.sendPointerMove(startNorm.nx, startNorm.ny);
          client.sendPointerButton(startNorm.nx, startNorm.ny, 0, true);
          directDragging = true;
          throttledMove(nx, ny, true);
        } else if (directDragging) {
          throttledMove(nx, ny);
        }
      }
    } else if (activeTouches.size === 2) {
      const [a, b] = Array.from(activeTouches.values());
      const dist = Math.hypot(b.x - a.x, b.y - a.y);
      const mid = { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 };
      const distRatio = pinchStartDist > 10 ? dist / pinchStartDist : 1;
      const midMove = Math.hypot(mid.x - pinchStartMid.x, mid.y - pinchStartMid.y);
      if (Math.abs(distRatio - 1) > 0.04 || midMove > 6) moved = true;

      if (Math.abs(distRatio - 1) > 0.06 || ui.zoom > 1.04) {
        // Focal-point anchored pinch-zoom & 2-finger pan
        const nextZoom = Math.max(1.0, Math.min(4.5, pinchStartZoom * distRatio));
        const base = getFittedRect();
        const vpCx = base.vw * 0.5;
        const vpCy = base.vh * 0.5;
        const startRelX = pinchStartMid.x - vpCx;
        const startRelY = pinchStartMid.y - vpCy;
        const curRelX = mid.x - vpCx;
        const curRelY = mid.y - vpCy;
        const scaleRatio = nextZoom / Math.max(0.01, pinchStartZoom);

        ui.zoom = nextZoom;
        ui.panX = (pinchStartPan.x - startRelX) * scaleRatio + curRelX;
        ui.panY = (pinchStartPan.y - startRelY) * scaleRatio + curRelY;
        clampPan();
        layoutCanvas();
      } else {
        // Two-finger vertical scroll when at 1x zoom
        wheelAccum += (mid.y - lastTwoFingerY);
        lastTwoFingerY = mid.y;
        while (wheelAccum >= 22) {
          client.sendWheel(120);
          wheelAccum -= 22;
        }
        while (wheelAccum <= -22) {
          client.sendWheel(-120);
          wheelAccum += 22;
        }
      }
    }
  }, { passive: false });

  stage.addEventListener('touchend', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    for (const t of ev.changedTouches) activeTouches.delete(t.identifier);

    if (activeTouches.size === 0) {
      if (directDragging) {
        client.sendPointerButton(ui.cursorX, ui.cursorY, 0, false);
        directDragging = false;
      } else if (!panningCanvas && !ignoreTap && !ui.dragLock && maxTouchCount === 1 && !moved) {
        // Crisp single/double tap in BOTH trackpad and direct-touch modes
        if (ui.touchMode === 'direct') {
          const { nx, ny } = screenToNorm(touchStartX, touchStartY);
          ui.cursorX = nx;
          ui.cursorY = ny;
          client.sendPointerMove(nx, ny);
        }
        const now = Date.now();
        if (now - lastTapMs < 260) {
          client.sendDoubleClick(ui.cursorX, ui.cursorY);
          lastTapMs = 0;
        } else {
          client.sendClick(ui.cursorX, ui.cursorY, 0);
          lastTapMs = now;
        }
      } else if (!ignoreTap && maxTouchCount === 2 && !moved) {
        client.sendClick(ui.cursorX, ui.cursorY, 1);
      }
      maxTouchCount = 0;
      ignoreTap = false;
      panningCanvas = false;
    }
  }, { passive: false });

  stage.addEventListener('touchcancel', () => {
    activeTouches.clear();
    maxTouchCount = 0;
    panningCanvas = false;
    if (directDragging) {
      client.sendPointerButton(ui.cursorX, ui.cursorY, 0, false);
      directDragging = false;
    }
  });

  // --- Desktop mouse & wheel ---
  stage.addEventListener('mousemove', (ev) => {
    if (!client.session) return;
    const { nx, ny } = screenToNorm(ev.clientX, ev.clientY);
    ui.cursorX = nx;
    ui.cursorY = ny;
    if (ui.touchMode === 'trackpad') layoutCanvas();
    throttledMove(nx, ny);
  });

  stage.addEventListener('mousedown', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    if (ui.dockMoreOpen) { ui.dockMoreOpen = false; syncDockUi(); }
    const { nx, ny } = screenToNorm(ev.clientX, ev.clientY);
    ui.cursorX = nx;
    ui.cursorY = ny;
    const btn = ev.button === 2 ? 1 : ev.button === 1 ? 2 : 0;
    client.sendPointerButton(nx, ny, btn, true);
  });

  stage.addEventListener('mouseup', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    const { nx, ny } = screenToNorm(ev.clientX, ev.clientY);
    const btn = ev.button === 2 ? 1 : ev.button === 1 ? 2 : 0;
    client.sendPointerButton(nx, ny, btn, false);
  });

  stage.addEventListener('contextmenu', (ev) => {
    if (client.session) ev.preventDefault();
  });

  stage.addEventListener('wheel', (ev) => {
    if (!client.session) return;
    ev.preventDefault();
    const delta = ev.deltaY > 0 ? -120 : 120;
    client.sendWheel(delta);
  }, { passive: false });

  // --- Desktop physical keyboard ---
  window.addEventListener('keydown', (ev) => {
    if (!client.session || ui.sheetType || ui.imeOpen) return;
    if (document.activeElement && ['INPUT', 'TEXTAREA'].includes(document.activeElement.tagName)) return;
    const vk = domEventToWinVk(ev);
    if (vk != null) {
      ev.preventDefault();
      client.sendKeyAction(vk, true);
    }
  });

  window.addEventListener('keyup', (ev) => {
    if (!client.session || ui.sheetType || ui.imeOpen) return;
    if (document.activeElement && ['INPUT', 'TEXTAREA'].includes(document.activeElement.tagName)) return;
    const vk = domEventToWinVk(ev);
    if (vk != null) {
      ev.preventDefault();
      client.sendKeyAction(vk, false);
    }
  });

  window.addEventListener('resize', () => {
    if (client.session) layoutCanvas();
  });
}

// ============================================================================
// Pure Native System Keyboard Bridge (Zero Floating Accessory Bar)
// ============================================================================
function openIme() {
  const inp = $('imeBridge');
  ui.imeOpen = true;
  ui.imeResetting = true;
  inp.value = IME_SENTINEL;
  ui.imeResetting = false;
  $('dockInput').classList.add('active');
  $('btnHudHideKbd').classList.remove('hidden');
  inp.focus();
  try { inp.setSelectionRange(1, 1); } catch {}
}

function closeIme() {
  ui.imeOpen = false;
  $('dockInput').classList.remove('active');
  $('btnHudHideKbd').classList.add('hidden');
  $('imeBridge').blur();
}

function initImeBridge() {
  const inp = $('imeBridge');
  let composing = false;

  inp.addEventListener('compositionstart', () => { composing = true; });
  inp.addEventListener('compositionend', () => {
    composing = false;
    flushImeInput();
  });

  inp.addEventListener('input', () => {
    if (ui.imeResetting || composing) return;
    flushImeInput();
  });

  inp.addEventListener('keydown', (ev) => {
    if (!ui.imeOpen) return;
    if (ev.key === 'Enter' && !composing) {
      ev.preventDefault();
      flushImeInput();
      client.sendKeyTap(KEY_TO_VK.Enter);
    } else if (ev.key === 'Backspace' && !composing && inp.value.replaceAll(IME_SENTINEL, '').length === 0) {
      ev.preventDefault();
      client.sendKeyTap(KEY_TO_VK.BS);
      resetImeSentinel();
    }
  });

  inp.addEventListener('blur', () => {
    if (ui.imeOpen) {
      ui.imeOpen = false;
      $('dockInput').classList.remove('active');
      $('btnHudHideKbd').classList.add('hidden');
    }
  });

  function flushImeInput() {
    const raw = inp.value;
    if (raw.length === 0) {
      client.sendKeyTap(KEY_TO_VK.BS);
      resetImeSentinel();
      return;
    }
    const clean = raw.replaceAll(IME_SENTINEL, '');
    if (clean.length > 0) {
      client.sendTextInput(clean);
      resetImeSentinel();
    }
  }

  function resetImeSentinel() {
    ui.imeResetting = true;
    inp.value = IME_SENTINEL;
    try { inp.setSelectionRange(1, 1); } catch {}
    ui.imeResetting = false;
  }
}

// ============================================================================
// Floating Rotary Scroll Wheel (Clockwise = Down, Counter-Clockwise = Up)
// ============================================================================
function toggleMouseWheel(open) {
  ui.mouseWheelOpen = open;
  $('mouseDockBtn').classList.toggle('hidden', open);
  $('rotaryWheel').classList.toggle('hidden', !open);
}

function initRotaryWheel() {
  const wheel = $('rotaryWheel');
  const knob = $('rotaryKnob');
  const centerBtn = $('rotaryCenter');
  let spinning = false;
  let lastAngle = 0;
  let accum = 0;
  let hasRotated = false;
  let draggingCenter = false;
  let dragStartX = 0;
  let dragStartY = 0;
  let wheelStartLeft = 0;
  let wheelStartTop = 0;

  function placeKnob(rad) {
    const r = 51;
    const cx = 75 + Math.cos(rad) * r;
    const cy = 75 + Math.sin(rad) * r;
    knob.style.left = `${cx}px`;
    knob.style.top = `${cy}px`;
  }

  wheel.addEventListener('pointerdown', (ev) => {
    if (ev.target === $('rotaryClose') || ev.target === centerBtn) return;
    ev.preventDefault();
    wheel.setPointerCapture(ev.pointerId);
    const rect = wheel.getBoundingClientRect();
    const dx = ev.clientX - (rect.left + rect.width * 0.5);
    const dy = ev.clientY - (rect.top + rect.height * 0.5);
    spinning = true;
    hasRotated = false;
    lastAngle = Math.atan2(dy, dx);
    accum = 0;
    placeKnob(lastAngle);
  });

  wheel.addEventListener('pointermove', (ev) => {
    if (!spinning) return;
    ev.preventDefault();
    const rect = wheel.getBoundingClientRect();
    const dx = ev.clientX - (rect.left + rect.width * 0.5);
    const dy = ev.clientY - (rect.top + rect.height * 0.5);
    if (Math.hypot(dx, dy) < 14) return;

    const ang = Math.atan2(dy, dx);
    let delta = ang - lastAngle;
    while (delta > Math.PI) delta -= Math.PI * 2;
    while (delta < -Math.PI) delta += Math.PI * 2;
    lastAngle = ang;
    accum += delta;
    if (Math.abs(delta) > 0.03) hasRotated = true;
    placeKnob(ang);

    const step = 0.42;
    while (accum >= step) {
      client.sendWheel(-120);
      accum -= step;
      hasRotated = true;
    }
    while (accum <= -step) {
      client.sendWheel(120);
      accum += step;
      hasRotated = true;
    }
  });

  wheel.addEventListener('pointerup', (ev) => {
    if (!spinning) return;
    spinning = false;
    if (!hasRotated) {
      const rect = wheel.getBoundingClientRect();
      const dy = ev.clientY - (rect.top + rect.height * 0.5);
      if (dy < -12) client.sendWheel(120);
      else if (dy > 12) client.sendWheel(-120);
    }
  });

  // Center button: tap = middle click, drag = reposition wheel anywhere
  let centerMoved = false;
  centerBtn.addEventListener('pointerdown', (ev) => {
    ev.stopPropagation();
    ev.preventDefault();
    centerBtn.setPointerCapture(ev.pointerId);
    draggingCenter = true;
    centerMoved = false;
    const rect = wheel.getBoundingClientRect();
    dragStartX = ev.clientX;
    dragStartY = ev.clientY;
    wheelStartLeft = rect.left;
    wheelStartTop = rect.top;
  });

  centerBtn.addEventListener('pointermove', (ev) => {
    if (!draggingCenter) return;
    const dx = ev.clientX - dragStartX;
    const dy = ev.clientY - dragStartY;
    if (Math.hypot(dx, dy) > 5) centerMoved = true;
    if (centerMoved) {
      const left = Math.max(8, Math.min(window.innerWidth - 158, wheelStartLeft + dx));
      const top = Math.max(56, Math.min(window.innerHeight - 168, wheelStartTop + dy));
      wheel.style.left = `${left}px`;
      wheel.style.top = `${top}px`;
      wheel.style.right = 'auto';
      wheel.style.bottom = 'auto';
    }
  });

  centerBtn.addEventListener('pointerup', (ev) => {
    if (!draggingCenter) return;
    ev.stopPropagation();
    draggingCenter = false;
    if (!centerMoved) {
      client.sendClick(ui.cursorX, ui.cursorY, 2);
      showFeedback('已发送鼠标中键');
    }
  });

  $('mouseDockBtn').onclick = () => toggleMouseWheel(true);
  $('rotaryClose').onclick = (ev) => {
    ev.stopPropagation();
    toggleMouseWheel(false);
  };
}

// ============================================================================
// Scheme A Frosted Glass Shortcut Strip
// ============================================================================
function resetStickyMods(notify = true) {
  MODIFIERS.forEach((m) => {
    if (ui.stickyMods[m]) {
      ui.stickyMods[m] = false;
      if (notify) client.sendKeyAction(KEY_TO_VK[m], false);
    }
  });
}

function toggleStickyMod(m) {
  ui.stickyMods[m] = !ui.stickyMods[m];
  client.sendKeyAction(KEY_TO_VK[m], ui.stickyMods[m]);
  showFeedback(ui.stickyMods[m] ? `按住修饰键 ${m}` : `松开修饰键 ${m}`);
  renderShortcutStrip();
}

function sendSingleKeyWithMods(keyName) {
  const vk = KEY_TO_VK[keyName];
  if (vk == null) return;
  const active = MODIFIERS.filter((m) => ui.stickyMods[m]);
  client.sendKeyTap(vk);
  showFeedback(active.length ? `发送 ${[...active, keyName].join('+')}` : `发送 ${keyName}`);
  if (active.length) {
    resetStickyMods(true);
    renderShortcutStrip();
  }
}

function renderShortcutStrip() {
  const strip = $('shortcutStrip');
  strip.classList.toggle('hidden', !ui.shortcutOpen);
  if (!ui.shortcutOpen) return;

  const filtered = ui.shortcuts.filter((s) => {
    if (ui.activeCat === '全部') return true;
    if (ui.activeCat === '我的') return s.custom || s.category === '我的';
    return s.category === ui.activeCat;
  });

  strip.innerHTML = '';

  // Top row: category segments + custom/manage buttons
  const topRow = document.createElement('div');
  topRow.className = 'strip-top-row';
  const catBar = document.createElement('div');
  catBar.className = 'cat-seg-bar';
  FILTER_CATEGORIES.forEach((c) => {
    const b = document.createElement('button');
    b.className = `cat-seg-btn${ui.activeCat === c ? ' active' : ''}`;
    b.textContent = c;
    b.onclick = () => { ui.activeCat = c; renderShortcutStrip(); };
    catBar.appendChild(b);
  });

  const ops = document.createElement('div');
  ops.className = 'strip-ops';
  const addB = document.createElement('button');
  addB.className = 'strip-pill pink';
  addB.textContent = '+ 自定义';
  addB.onclick = () => openShortcutBuilder(null);
  const mgrB = document.createElement('button');
  mgrB.className = 'strip-pill';
  mgrB.textContent = '管理';
  mgrB.onclick = () => openShortcutManager();
  ops.append(addB, mgrB);
  topRow.append(catBar, ops);
  strip.appendChild(topRow);

  // Row 1: sticky modifiers + frequent single keys
  const r1 = document.createElement('div');
  r1.className = 'key-scroll';
  MODIFIERS.forEach((m) => {
    const b = document.createElement('button');
    b.className = `key-chip${ui.stickyMods[m] ? ' active' : ''}`;
    b.textContent = m;
    b.onclick = () => toggleStickyMod(m);
    r1.appendChild(b);
  });
  ['Esc', 'Tab', 'Enter', 'BS', 'Del', '↑', '↓', '←', '→', 'Home', 'End'].forEach((k) => {
    const b = document.createElement('button');
    b.className = 'key-chip';
    b.textContent = k;
    b.onclick = () => sendSingleKeyWithMods(k);
    r1.appendChild(b);
  });
  strip.appendChild(r1);

  // Row 2: custom & preset shortcuts (tap = trigger, long-press = edit)
  const r2 = document.createElement('div');
  r2.className = 'key-scroll';
  filtered.forEach((sc) => {
    const formula = formatFormula(sc);
    const isMacro = (sc.steps || []).length > 1;
    const b = document.createElement('button');
    b.className = 'key-chip' +
      (sc.danger ? ' danger' : isMacro ? ' macro' : sc.custom ? ' custom' : '');
    const title = (sc.label || '').trim() || formula;
    if (title !== formula && !sc.special) {
      b.innerHTML = `<span>${escapeHtml(title)}</span><span class="sub">${escapeHtml(formula)}</span>`;
    } else {
      b.textContent = title;
    }

    let lpTimer = null;
    let lpTriggered = false;
    b.addEventListener('pointerdown', () => {
      lpTriggered = false;
      if (!sc.special) {
        lpTimer = setTimeout(() => {
          lpTriggered = true;
          openShortcutBuilder(sc);
        }, 520);
      }
    });
    const cancelLp = () => clearTimeout(lpTimer);
    b.addEventListener('pointerup', cancelLp);
    b.addEventListener('pointercancel', cancelLp);
    b.addEventListener('pointerleave', cancelLp);

    b.onclick = () => {
      if (lpTriggered) return;
      const prefix = isMacro ? '宏 · ' : '';
      showFeedback(`${prefix}${title !== formula ? `${title} (${formula})` : title}`);
      executeShortcut(client, sc);
    };
    r2.appendChild(b);
  });

  const tailAdd = document.createElement('button');
  tailAdd.className = 'key-chip add-tail';
  tailAdd.textContent = '+ 添加';
  tailAdd.onclick = () => openShortcutBuilder(null);
  r2.appendChild(tailAdd);
  strip.appendChild(r2);
}

// ============================================================================
// iOS 18 Bottom Sheets (Builder, Manager, Quality, File Transfer, Clipboard)
// ============================================================================
function openSheet(type, htmlOrRenderFn) {
  ui.sheetType = type;
  ui.fileSheetOpen = (type === 'files');
  const bd = $('sheetBackdrop');
  bd.classList.remove('hidden');
  bd.innerHTML = '';
  const sheet = document.createElement('div');
  sheet.className = 'ios-sheet';
  sheet.onclick = (e) => e.stopPropagation();
  bd.onclick = () => closeSheet();
  bd.appendChild(sheet);
  htmlOrRenderFn(sheet);
}

function closeSheet() {
  ui.sheetType = null;
  ui.fileSheetOpen = false;
  const bd = $('sheetBackdrop');
  bd.classList.add('hidden');
  bd.innerHTML = '';
}

function openShortcutBuilder(editing) {
  const st = {
    isMacro: editing ? (editing.steps || []).length > 1 : false,
    mods: editing && editing.steps?.[0] ? [...editing.steps[0].mods] : ['Win', 'Shift'],
    key: editing && editing.steps?.[0] ? editing.steps[0].key : 'S',
    macroSteps: editing && (editing.steps || []).length > 1
      ? JSON.parse(JSON.stringify(editing.steps))
      : [],
    label: editing ? (editing.label || '') : '',
    category: editing && EDITABLE_CATEGORIES.includes(editing.category) ? editing.category : '我的',
    pickerTab: 0,
  };

  function render(sheet) {
    const draft = { mods: [...st.mods], key: st.key };
    const draftValid = Boolean(draft.key || draft.mods.length);
    const canSave = st.isMacro ? (st.macroSteps.length > 0 || draftValid) : draftValid;
    const preview = st.isMacro
      ? (st.macroSteps.length ? st.macroSteps.map(formatStep).join(' → ') : (draftValid ? formatStep(draft) : '请先组合按键并加入步骤'))
      : (draftValid ? formatStep(draft) : '请选择修饰键或主按键');

    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="sbCancel" class="sheet-nav-btn" type="button">取消</button>
        <h4>${editing ? '编辑快捷键' : '新建快捷键'}</h4>
        <button id="sbSave" class="sheet-nav-btn primary" type="button" ${canSave ? '' : 'disabled'}>保存</button>
      </div>
      <div class="sheet-body" id="sbBody"></div>
    `;
    sheet.querySelector('#sbCancel').onclick = () => closeSheet();
    sheet.querySelector('#sbSave').onclick = () => {
      if (!canSave) return;
      const steps = st.isMacro
        ? (st.macroSteps.length ? st.macroSteps : [draft])
        : [draft];
      const formula = steps.map(formatStep).join(' → ');
      const label = (st.label || '').trim() || formula;
      if (editing) {
        ui.shortcuts = ui.shortcuts.map((s) => (
          s.id === editing.id ? { ...s, label, category: st.category, steps } : s
        ));
      } else {
        ui.shortcuts = [{
          id: `web_sc_${Date.now()}`,
          label,
          category: st.category,
          custom: true,
          steps,
        }, ...ui.shortcuts];
      }
      saveShortcuts(ui.shortcuts);
      renderShortcutStrip();
      closeSheet();
      showToast('快捷键已保存');
    };

    const body = sheet.querySelector('#sbBody');
    // Mode seg
    const modeSeg = document.createElement('div');
    modeSeg.className = 'sheet-seg';
    ['单次组合键', '多步连续宏'].forEach((t, idx) => {
      const b = document.createElement('button');
      b.className = (idx === 1) === st.isMacro ? 'active' : '';
      b.textContent = t;
      b.onclick = () => {
        st.isMacro = idx === 1;
        if (st.isMacro && st.macroSteps.length === 0 && draftValid) {
          st.macroSteps = [{ mods: [...st.mods], key: st.key }];
        }
        render(sheet);
      };
      modeSeg.appendChild(b);
    });
    body.appendChild(modeSeg);

    // Preview
    const pv = document.createElement('div');
    pv.className = `preview-box${st.isMacro ? ' macro' : ''}`;
    pv.innerHTML = `<span>${escapeHtml(preview)}</span>`;
    if (st.isMacro) {
      const addStep = document.createElement('button');
      addStep.className = 'strip-pill';
      addStep.textContent = '+ 加入步骤';
      addStep.onclick = () => {
        if (!draftValid || st.macroSteps.length >= 6) return;
        st.macroSteps.push({ mods: [...st.mods], key: st.key });
        render(sheet);
      };
      pv.appendChild(addStep);
    }
    body.appendChild(pv);

    if (st.isMacro && st.macroSteps.length) {
      const stepsWrap = document.createElement('div');
      stepsWrap.style.cssText = 'display:flex;flex-wrap:wrap;gap:6px;margin-top:8px';
      st.macroSteps.forEach((ms, i) => {
        const chip = document.createElement('button');
        chip.className = 'strip-pill';
        chip.textContent = `${i + 1}. ${formatStep(ms)} ✕`;
        chip.onclick = () => { st.macroSteps.splice(i, 1); render(sheet); };
        stepsWrap.appendChild(chip);
      });
      body.appendChild(stepsWrap);
    }

    // Presets
    const secPre = document.createElement('div');
    secPre.className = 'sheet-sec';
    secPre.textContent = '热门模板（一键填入）';
    body.appendChild(secPre);
    const preRow = document.createElement('div');
    preRow.className = 'key-scroll';
    PRESET_TEMPLATES.forEach((p) => {
      const b = document.createElement('button');
      b.className = 'strip-pill';
      b.textContent = `${p.label} · ${formatFormula(p)}`;
      b.onclick = () => {
        st.label = p.label;
        st.category = p.category;
        st.isMacro = p.steps.length > 1;
        st.macroSteps = st.isMacro ? JSON.parse(JSON.stringify(p.steps)) : [];
        const last = p.steps[p.steps.length - 1];
        st.mods = [...last.mods];
        st.key = last.key;
        render(sheet);
      };
      preRow.appendChild(b);
    });
    body.appendChild(preRow);

    // Modifiers
    const secMod = document.createElement('div');
    secMod.className = 'sheet-sec';
    secMod.textContent = '1. 修饰键（可多选或全不选）';
    body.appendChild(secMod);
    const modRow = document.createElement('div');
    modRow.style.cssText = 'display:grid;grid-template-columns:repeat(4,1fr);gap:6px';
    MODIFIERS.forEach((m) => {
      const b = document.createElement('button');
      b.className = `keycap${st.mods.includes(m) ? ' selected' : ''}`;
      b.textContent = m;
      b.onclick = () => {
        if (st.mods.includes(m)) st.mods = st.mods.filter((x) => x !== m);
        else {
          st.mods.push(m);
          st.mods.sort((a, b2) => MODIFIERS.indexOf(a) - MODIFIERS.indexOf(b2));
        }
        render(sheet);
      };
      modRow.appendChild(b);
    });
    body.appendChild(modRow);

    // Main key picker
    const secKey = document.createElement('div');
    secKey.className = 'sheet-sec';
    secKey.textContent = '2. 主按键';
    body.appendChild(secKey);
    const tabSeg = document.createElement('div');
    tabSeg.className = 'sheet-seg';
    tabSeg.style.marginBottom = '8px';
    ['字母', 'F1–F12', '导航', '数字符号'].forEach((t, idx) => {
      const b = document.createElement('button');
      b.className = st.pickerTab === idx ? 'active' : '';
      b.textContent = t;
      b.onclick = () => { st.pickerTab = idx; render(sheet); };
      tabSeg.appendChild(b);
    });
    body.appendChild(tabSeg);

    const keyLists = [ALPHA_KEYS, FN_KEYS, NAV_KEYS, NUMSYM_KEYS];
    const grid = document.createElement('div');
    grid.className = 'keycap-grid';
    keyLists[st.pickerTab].forEach((k) => {
      const b = document.createElement('button');
      b.className = `keycap${st.key === k ? ' selected' : ''}`;
      b.textContent = k;
      b.onclick = () => { st.key = (st.key === k ? '' : k); render(sheet); };
      grid.appendChild(b);
    });
    body.appendChild(grid);

    // Label & Category
    const secMeta = document.createElement('div');
    secMeta.className = 'sheet-sec';
    secMeta.textContent = '3. 名称与分组';
    body.appendChild(secMeta);
    const grp = document.createElement('div');
    grp.className = 'sheet-group-card';
    grp.innerHTML = `
      <div class="sheet-form-row">
        <span>显示名称</span>
        <input id="sbLabelInput" placeholder="可选，留空自动用键名" value="${escapeAttr(st.label)}">
      </div>
      <div class="sheet-form-row">
        <span>所属分组</span>
        <div id="sbCatWrap" style="display:flex;gap:5px;flex-wrap:wrap"></div>
      </div>
    `;
    grp.querySelector('#sbLabelInput').oninput = (ev) => { st.label = ev.target.value; };
    const catWrap = grp.querySelector('#sbCatWrap');
    EDITABLE_CATEGORIES.forEach((c) => {
      const b = document.createElement('button');
      b.className = `strip-pill${st.category === c ? ' pink' : ''}`;
      b.textContent = c;
      b.onclick = () => { st.category = c; render(sheet); };
      catWrap.appendChild(b);
    });
    body.appendChild(grp);
  }

  openSheet('builder', render);
}

function openShortcutManager() {
  function render(sheet) {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="smReset" class="sheet-nav-btn" type="button">恢复默认</button>
        <h4>管理快捷键</h4>
        <button id="smDone" class="sheet-nav-btn primary" type="button">完成</button>
      </div>
      <div class="sheet-body" id="smBody"></div>
    `;
    sheet.querySelector('#smDone').onclick = () => closeSheet();
    sheet.querySelector('#smReset').onclick = () => {
      if (!window.confirm('确定恢复为默认快捷键？')) return;
      ui.shortcuts = defaultShortcuts();
      saveShortcuts(ui.shortcuts);
      renderShortcutStrip();
      render(sheet);
    };

    const body = sheet.querySelector('#smBody');
    ui.shortcuts.forEach((sc, idx) => {
      const row = document.createElement('div');
      row.className = 'mgr-row';
      const formula = formatFormula(sc);
      row.innerHTML = `
        <div style="flex:1;min-width:0">
          <div style="font-size:13.5px;font-weight:600">${escapeHtml(sc.label || formula)} <span style="font-size:10.5px;color:rgba(235,235,245,0.6)">${escapeHtml(sc.category)}</span></div>
          <div style="font-size:11.5px;color:rgba(235,235,245,0.65)">${escapeHtml(formula)}</div>
        </div>
      `;
      const up = document.createElement('button');
      up.className = 'strip-pill';
      up.textContent = '↑';
      up.disabled = idx === 0;
      up.onclick = () => {
        [ui.shortcuts[idx - 1], ui.shortcuts[idx]] = [ui.shortcuts[idx], ui.shortcuts[idx - 1]];
        saveShortcuts(ui.shortcuts);
        renderShortcutStrip();
        render(sheet);
      };
      const dn = document.createElement('button');
      dn.className = 'strip-pill';
      dn.textContent = '↓';
      dn.disabled = idx === ui.shortcuts.length - 1;
      dn.onclick = () => {
        [ui.shortcuts[idx + 1], ui.shortcuts[idx]] = [ui.shortcuts[idx], ui.shortcuts[idx + 1]];
        saveShortcuts(ui.shortcuts);
        renderShortcutStrip();
        render(sheet);
      };
      row.append(up, dn);
      if (!sc.special) {
        const ed = document.createElement('button');
        ed.className = 'strip-pill';
        ed.textContent = '改';
        ed.onclick = () => openShortcutBuilder(sc);
        row.appendChild(ed);
      }
      const del = document.createElement('button');
      del.className = 'strip-pill';
      del.style.color = '#FF6961';
      del.textContent = '删';
      del.onclick = () => {
        ui.shortcuts.splice(idx, 1);
        saveShortcuts(ui.shortcuts);
        renderShortcutStrip();
        render(sheet);
      };
      row.appendChild(del);
      body.appendChild(row);
    });

    const addBtn = document.createElement('button');
    addBtn.className = 'btn-primary';
    addBtn.style.marginTop = '8px';
    addBtn.textContent = '+ 新建自定义快捷键';
    addBtn.onclick = () => openShortcutBuilder(null);
    body.appendChild(addBtn);
  }
  openSheet('manager', render);
}

function openQualitySheet() {
  const sess = client.session;
  if (!sess) return;
  openSheet('quality', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <span style="width:44px"></span>
        <h4>画质与帧率设置</h4>
        <button id="qDone" class="sheet-nav-btn primary" type="button">完成</button>
      </div>
      <div class="sheet-body">
        <div class="sheet-sec">画面分辨率 / 压缩质量</div>
        <div id="qPresetWrap" class="choice-wrap"></div>
        <div class="sheet-sec">目标帧率上限（WebSocket 中继）</div>
        <div id="qFpsWrap" class="choice-wrap"></div>
        <div class="sheet-sec">缩放视图</div>
        <button id="qResetZoom" class="btn-ghost" style="background:var(--sheet-group);color:#fff" type="button">重置画面缩放到 100%</button>
      </div>
    `;
    sheet.querySelector('#qDone').onclick = () => closeSheet();
    sheet.querySelector('#qResetZoom').onclick = () => {
      ui.zoom = 1; ui.panX = 0; ui.panY = 0; layoutCanvas(); closeSheet();
    };

    const qWrap = sheet.querySelector('#qPresetWrap');
    QUALITY_PRESETS.forEach((opt) => {
      const b = document.createElement('button');
      b.className = `choice-pill${sess.qualityPreset === opt.index ? ' active' : ''}`;
      b.textContent = opt.label;
      b.onclick = () => { client.setQuality(opt.index); closeSheet(); };
      qWrap.appendChild(b);
    });

    const fWrap = sheet.querySelector('#qFpsWrap');
    [15, 30, 45, 60, 90, 120].forEach((fps) => {
      const b = document.createElement('button');
      b.className = `choice-pill${sess.maxFps === fps ? ' active' : ''}`;
      b.textContent = `${fps} FPS`;
      b.onclick = () => { client.setFrameRate(fps); closeSheet(); };
      fWrap.appendChild(b);
    });
  });
}

function renderFileSheet() {
  const sess = client.session;
  if (!sess) return;
  openSheet('files', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="ftUpload" class="sheet-nav-btn primary" type="button">+ 上传文件</button>
        <h4>远端文件传输</h4>
        <button id="ftDone" class="sheet-nav-btn primary" type="button">关闭</button>
      </div>
      <div class="sheet-body" id="ftBody"></div>
    `;
    sheet.querySelector('#ftDone').onclick = () => closeSheet();
    sheet.querySelector('#ftUpload').onclick = () => {
      const inp = $('fileUploadInput');
      inp.value = '';
      inp.onchange = async () => {
        const f = inp.files?.[0];
        if (!f) return;
        await client.uploadFileToRemote(f, sess.remotePath || '');
        renderFileSheet();
      };
      inp.click();
    };

    const body = sheet.querySelector('#ftBody');
    const pathBar = document.createElement('div');
    pathBar.style.cssText = 'display:flex;align-items:center;gap:6px;margin-bottom:10px';
    const upBtn = document.createElement('button');
    upBtn.className = 'strip-pill';
    upBtn.textContent = '⬆ 上级';
    upBtn.onclick = () => {
      const cur = (sess.remotePath || '').replace(/[\\/]+$/, '');
      if (!cur || /^[A-Za-z]:$/.test(cur)) client.listRemoteDir('');
      else {
        const idx = Math.max(cur.lastIndexOf('\\'), cur.lastIndexOf('/'));
        client.listRemoteDir(idx <= 2 ? '' : cur.slice(0, idx));
      }
    };
    const pathTxt = document.createElement('span');
    pathTxt.style.cssText = 'font-size:12px;color:rgba(235,235,245,0.75);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1';
    pathTxt.textContent = sess.remotePath || '此电脑（盘符列表）';
    const refBtn = document.createElement('button');
    refBtn.className = 'strip-pill';
    refBtn.textContent = '刷新';
    refBtn.onclick = () => client.listRemoteDir(sess.remotePath || '');
    pathBar.append(upBtn, pathTxt, refBtn);
    body.appendChild(pathBar);

    if (sess.transfers.length > 0) {
      const sec = document.createElement('div');
      sec.className = 'sheet-sec';
      sec.textContent = '最近传输任务';
      body.appendChild(sec);
      const tBox = document.createElement('div');
      tBox.className = 'sheet-group-card';
      tBox.style.marginBottom = '10px';
      sess.transfers.slice(0, 5).forEach((t) => {
        const pct = t.totalBytes > 0 ? Math.min(100, Math.round((t.transferredBytes / t.totalBytes) * 100)) : (t.status === 'completed' ? 100 : 0);
        const r = document.createElement('div');
        r.className = 'file-row';
        r.innerHTML = `
          <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1">${t.direction === 'upload' ? '⬆' : '⬇'} ${escapeHtml(t.fileName)}</span>
          <span style="font-size:12px;color:${t.status === 'failed' ? '#FF6961' : '#30D158'}">${t.status === 'completed' ? '完成' : t.status === 'failed' ? '失败' : `${pct}%`}</span>
        `;
        tBox.appendChild(r);
      });
      body.appendChild(tBox);
    }

    const listBox = document.createElement('div');
    listBox.className = 'sheet-group-card';
    if (!sess.remoteEntries || sess.remoteEntries.length === 0) {
      listBox.innerHTML = '<div style="padding:16px;text-align:center;color:rgba(235,235,245,0.6);font-size:13px">目录为空或正在加载...</div>';
    } else {
      sess.remoteEntries.forEach((ent) => {
        const r = document.createElement('div');
        r.className = 'file-row';
        r.innerHTML = `
          <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1">${ent.is_dir ? '📁' : '📄'} ${escapeHtml(ent.name)}</span>
        `;
        const btn = document.createElement('button');
        btn.className = 'strip-pill' + (ent.is_dir ? '' : ' pink');
        btn.textContent = ent.is_dir ? '打开' : `下载 (${formatBytes(ent.size)})`;
        btn.onclick = () => {
          if (ent.is_dir) client.listRemoteDir(ent.path);
          else client.downloadRemoteFile(ent.path, ent.name);
        };
        r.appendChild(btn);
        listBox.appendChild(r);
      });
    }
    body.appendChild(listBox);
  });
}

async function handlePushClipboard() {
  if (navigator.clipboard && navigator.clipboard.readText) {
    try {
      const txt = await navigator.clipboard.readText();
      if (txt) {
        client.pushClipboardText(txt);
        showFeedback('已推送剪贴板到远端电脑');
        return;
      }
    } catch {
      // Fallback below (HTTP or Safari permission)
    }
  }
  openSheet('clipboard', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <button id="cbCancel" class="sheet-nav-btn" type="button">取消</button>
        <h4>推送文本到远端剪贴板</h4>
        <button id="cbSend" class="sheet-nav-btn primary" type="button">发送</button>
      </div>
      <div class="sheet-body">
        <textarea id="cbText" rows="5" style="width:100%;background:var(--sheet-group);color:#fff;border:0.7px solid rgba(255,255,255,0.16);border-radius:12px;padding:10px;font-size:14px;outline:none" placeholder="长按粘贴要传给远端电脑的文本..."></textarea>
      </div>
    `;
    sheet.querySelector('#cbCancel').onclick = () => closeSheet();
    sheet.querySelector('#cbSend').onclick = () => {
      const val = sheet.querySelector('#cbText').value;
      if (val) {
        client.pushClipboardText(val);
        showFeedback('已推送剪贴板到远端电脑');
      }
      closeSheet();
    };
  });
}

function handleRemoteClipboard(text) {
  if (!text) return;
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(
      () => showFeedback('已同步远端剪贴板'),
      () => showFeedback('收到远端剪贴板文本'),
    );
  } else {
    showFeedback('收到远端剪贴板文本');
  }
}

// ============================================================================
// UI Helpers & Event Wiring
// ============================================================================
function isStandalonePwa() {
  return window.matchMedia('(display-mode: standalone)').matches ||
    window.navigator.standalone === true;
}

function isIosSafari() {
  return /iPhone|iPad|iPod/i.test(navigator.userAgent);
}

function syncFullscreenBtn() {
  const btn = $('btnHudFullscreen');
  if (!btn) return;
  const fsActive = Boolean(document.fullscreenElement || document.webkitFullscreenElement);
  btn.textContent = '⛶';
  btn.classList.toggle('active', fsActive);
}

function toggleFullscreenOrGuide() {
  ui.lastUiTapMs = Date.now();
  const fsEl = document.fullscreenElement || document.webkitFullscreenElement;
  if (fsEl) {
    const exit = document.exitFullscreen || document.webkitExitFullscreen;
    if (exit) exit.call(document);
    return;
  }

  const root = document.documentElement;
  const reqFs = root.requestFullscreen || root.webkitRequestFullscreen;
  if (reqFs && !isIosSafari()) {
    Promise.resolve(reqFs.call(root)).catch(() => {
      ui.hudVisible = false;
      syncDockUi();
      showFeedback('已隐藏工具栏进入全屏');
    });
    return;
  }

  // On iPhone already launched from Home Screen (true fullscreen PWA), collapse HUD for 100% pure canvas
  if (isIosSafari() && isStandalonePwa()) {
    ui.hudVisible = false;
    syncDockUi();
    showFeedback('已进入纯净全屏，点右上角可恢复工具栏');
    return;
  }

  // On iPhone normal Safari tab: Apple blocks Fullscreen API; guide user to 1-time Add to Home Screen
  openSheet('ios_fs_guide', (sheet) => {
    sheet.innerHTML = `
      <div class="sheet-grabber"></div>
      <div class="sheet-nav">
        <span style="width:44px"></span>
        <h4>iPhone 真全屏 & 防误触指南</h4>
        <button id="fsDone" class="sheet-nav-btn primary" type="button">知道了</button>
      </div>
      <div class="sheet-body" style="font-size:13.5px;line-height:1.65;color:rgba(255,255,255,0.88)">
        <p style="margin:0 0 10px">苹果系统限制普通 Safari 标签页无法隐藏底部地址栏。只需操作一次即可变成<strong>真正的独立全屏 App（且永不掉签）</strong>：</p>
        <div class="sheet-group-card" style="padding:12px 14px;margin-bottom:14px">
          <div style="margin-bottom:8px"><strong>第 1 步：</strong>点击 Safari 底部中间的 <strong>「分享 ⬆」</strong> 按钮</div>
          <div style="margin-bottom:8px"><strong>第 2 步：</strong>向上滑菜单，点击 <strong>「添加到主屏幕」</strong></div>
          <div><strong>第 3 步：</strong>回到手机桌面点击 <strong>「灵犀控」</strong> 图标打开 → 自动真全屏、彻底告别 Safari 地址栏和手势误触！</div>
        </div>
        <button id="fsHideHudNow" class="btn-primary" type="button">先隐藏当前工具栏（最大化画面）</button>
      </div>
    `;
    sheet.querySelector('#fsDone').onclick = () => closeSheet();
    sheet.querySelector('#fsHideHudNow').onclick = () => {
      closeSheet();
      ui.hudVisible = false;
      syncDockUi();
      showFeedback('已隐藏工具栏，点右上角恢复');
    };
  });
}

function syncDockUi() {
  const isTrackpad = ui.touchMode === 'trackpad';
  $('dockModeLabel').textContent = isTrackpad ? '触控板' : '直触';
  $('dockModeSvg').innerHTML = isTrackpad
    ? '<rect x="3" y="4" width="18" height="16" rx="3.5"/><line x1="3" y1="15" x2="21" y2="15"/><line x1="12" y1="15" x2="12" y2="20"/>'
    : '<path d="M12 11V5a1.5 1.5 0 0 1 3 0v6"/><path d="M15 9.5a1.5 1.5 0 0 1 3 0v4.5a6 6 0 0 1-6 6h-1.2a5.5 5.5 0 0 1-4.6-2.5L4.4 14a1.4 1.4 0 0 1 2.2-1.7L9 14.5V6.5a1.5 1.5 0 0 1 3 0"/>';
  $('dockShortcut').classList.toggle('active', ui.shortcutOpen);
  $('dockDragLock').classList.toggle('warn-active', ui.dragLock);
  $('dockDragLabel').textContent = ui.dragLock ? '松开' : '拖拽锁';
  $('dockDragSvg').innerHTML = ui.dragLock
    ? '<rect x="5" y="11" width="14" height="10" rx="2.5"/><path d="M8 11V7.5a4 4 0 0 1 7.6-1.6"/>'
    : '<rect x="5" y="11" width="14" height="10" rx="2.5"/><path d="M8 11V7.5a4 4 0 0 1 8 0V11"/>';
  $('dockMoreOrb').classList.toggle('open', ui.dockMoreOpen);
  $('dockMorePop').classList.toggle('hidden', !ui.dockMoreOpen);
  $('viewerTopHud').classList.toggle('hidden', !ui.hudVisible);
  $('viewerBottomStack').classList.toggle('hidden', !ui.hudVisible);
  $('btnHudRestore').classList.toggle('hidden', ui.hudVisible);
  $('mouseDockBtn').classList.toggle('raised', ui.hudVisible && ui.shortcutOpen);
  syncFullscreenBtn();
}

function escapeHtml(s) {
  return String(s || '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function escapeAttr(s) {
  return escapeHtml(s).replaceAll("'", '&#39;');
}

function formatBytes(n) {
  const v = Number(n || 0);
  if (v < 1024) return `${v}B`;
  if (v < 1024 * 1024) return `${(v / 1024).toFixed(1)}KB`;
  return `${(v / (1024 * 1024)).toFixed(1)}MB`;
}

function bootstrap() {
  applyTheme(localStorage.getItem(THEME_STORAGE_KEY) || 'system');
  initPwaTip();
  initCanvasInteractions();
  initImeBridge();
  initRotaryWheel();

  // Login actions
  $('btnLogin').onclick = () => doLogin();
  $('loginPassword').onkeydown = (e) => { if (e.key === 'Enter') doLogin(); };
  $('btnToggleServerUrl').onclick = () => {
    const w = $('customServerWrap');
    w.classList.toggle('hidden');
    if (!w.classList.contains('hidden') && !$('loginServerUrl').value) {
      $('loginServerUrl').value = window.location.origin;
    }
  };

  // Home tabs (iOS floating pill slider)
  document.querySelectorAll('.home-nav .nav-item').forEach((btn) => {
    btn.onclick = () => {
      ui.tab = btn.dataset.tab;
      const idx = Number(btn.dataset.idx || 0);
      const slider = $('homeTabSlider');
      if (slider) slider.style.transform = `translateX(${idx * 100}%)`;
      document.querySelectorAll('.home-nav .nav-item').forEach((b) => b.classList.toggle('active', b === btn));
      $('tabAssist').classList.toggle('hidden', ui.tab !== 'assist');
      $('tabDevices').classList.toggle('hidden', ui.tab !== 'devices');
      $('tabSettings').classList.toggle('hidden', ui.tab !== 'settings');
      if (ui.tab === 'devices') refreshDevices();
    };
  });

  $('btnConnectNow').onclick = async () => {
    if (ui.connecting) return;
    const id = normalizeDeviceId($('connectPeerId').value);
    const code = $('connectCode').value.trim();
    $('connectErr').textContent = '';
    ui.connecting = true;
    $('btnConnectNow').disabled = true;
    $('btnConnectNow').textContent = '连接中...';
    try {
      await startRemoteSession(id, code, code.length === 0);
    } catch (e) {
      $('connectErr').textContent = e.message || '连接失败';
    } finally {
      ui.connecting = false;
      $('btnConnectNow').disabled = false;
      $('btnConnectNow').textContent = '立即发起远程控制';
    }
  };

  $('btnQuickRefresh').onclick = () => refreshDevices();
  $('btnRefreshDevices').onclick = () => refreshDevices();
  $('btnLogout').onclick = () => doLogout();
  $('btnManageShortcutsSettings').onclick = () => openShortcutManager();
  document.querySelectorAll('#themeSeg button').forEach((b) => {
    b.onclick = () => applyTheme(b.dataset.theme);
  });

  // Viewer HUD & Dock
  document.addEventListener('fullscreenchange', () => {
    syncFullscreenBtn();
    if (client.session) layoutCanvas();
  });
  document.addEventListener('webkitfullscreenchange', () => {
    syncFullscreenBtn();
    if (client.session) layoutCanvas();
  });
  $('btnHudZoom').onclick = () => {
    ui.lastUiTapMs = Date.now();
    ui.zoom = 1.0;
    ui.panX = 0;
    ui.panY = 0;
    layoutCanvas();
    showFeedback('画面已重置为 100%');
  };
  $('btnHudFullscreen').onclick = () => toggleFullscreenOrGuide();
  $('btnHudQuality').onclick = () => { ui.lastUiTapMs = Date.now(); openQualitySheet(); };
  $('btnHudMonitor').onclick = () => {
    const sess = client.session;
    if (!sess || sess.monitors.length <= 1) return;
    let next = 0;
    if (sess.activeMonitor < 0) next = 0;
    else if (sess.activeMonitor + 1 < sess.monitors.length) next = sess.activeMonitor + 1;
    else next = -1;
    client.setMonitor(next);
  };
  $('btnHudAudio').onclick = () => {
    if (!client.session) return;
    client.setAudioEnabled(!client.session.audioEnabled);
  };
  $('btnHudFiles').onclick = () => {
    if (!client.session) return;
    client.listRemoteDir(client.session.remotePath || '');
    renderFileSheet();
  };
  $('btnHudHideKbd').onclick = () => closeIme();
  const collapseBtn = $('btnHudCollapse');
  if (collapseBtn) collapseBtn.onclick = () => { ui.lastUiTapMs = Date.now(); ui.hudVisible = false; syncDockUi(); };
  $('btnHudRestore').onclick = () => { ui.lastUiTapMs = Date.now(); ui.hudVisible = true; syncDockUi(); };
  $('btnHudDisconnect').onclick = () => {
    ui.lastUiTapMs = Date.now();
    openDisconnectConfirmSheet();
  };

  // Wakeup / network recovery probe for iOS Safari, Android Chrome & desktop sleep
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && client.token) {
      client.probeOrReconnectSignal();
    }
  });
  window.addEventListener('pageshow', (ev) => {
    if (ev.persisted && client.token) {
      client.probeOrReconnectSignal();
    }
  });
  window.addEventListener('online', () => {
    if (client.token) {
      client.probeOrReconnectSignal();
    }
  });

  $('dockMode').onclick = () => {
    ui.touchMode = ui.touchMode === 'trackpad' ? 'direct' : 'trackpad';
    client.setCursorOverlay(ui.touchMode === 'direct');
    layoutCanvas();
    syncDockUi();
  };
  $('dockInput').onclick = () => {
    if (ui.imeOpen) closeIme();
    else openIme();
  };
  $('dockRightClick').onclick = () => {
    client.sendClick(ui.cursorX, ui.cursorY, 1);
    showFeedback('已发送鼠标右键');
  };
  $('dockShortcut').onclick = () => {
    ui.lastUiTapMs = Date.now();
    ui.dockMoreOpen = false;
    ui.shortcutOpen = !ui.shortcutOpen;
    syncDockUi();
    renderShortcutStrip();
  };
  $('dockMoreOrb').onclick = () => {
    ui.lastUiTapMs = Date.now();
    ui.dockMoreOpen = !ui.dockMoreOpen;
    syncDockUi();
  };
  $('dockClipboard').onclick = () => {
    ui.dockMoreOpen = false;
    syncDockUi();
    handlePushClipboard();
  };
  $('popFullscreen').onclick = () => {
    ui.dockMoreOpen = false;
    syncDockUi();
    toggleFullscreenOrGuide();
  };
  $('popCollapseHud').onclick = () => {
    ui.lastUiTapMs = Date.now();
    ui.dockMoreOpen = false;
    ui.shortcutOpen = false;
    ui.hudVisible = false;
    syncDockUi();
  };
  $('dockDragLock').onclick = () => {
    ui.lastUiTapMs = Date.now();
    ui.dragLock = !ui.dragLock;
    client.sendPointerButton(ui.cursorX, ui.cursorY, 0, ui.dragLock);
    syncDockUi();
  };

  // Auto-restore saved login session
  try {
    const saved = JSON.parse(localStorage.getItem(AUTH_STORAGE_KEY) || 'null');
    if (saved && saved.token && saved.username) {
      client.restoreSession(saved.serverBaseUrl || window.location.origin, saved.token, saved.username);
      enterHome();
    }
  } catch {
    // Show login view
  }
}

bootstrap();
