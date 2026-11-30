pub const ADMIN_HTML: &str = r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>RemoteControl 服务端管理后台</title>
<style>
  :root {
    --bg: #f4f6fa; --card: #ffffff; --border: #e5e7eb; --text: #1f2937;
    --muted: #6b7280; --accent: #2563eb; --accent-h: #1d4ed8;
    --ok: #16a34a; --ok-bg: #dcfce7; --danger: #dc2626; --danger-bg: #fee2e2;
  }
  * { box-sizing: border-box; }
  body { margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Microsoft YaHei", sans-serif; background: var(--bg); color: var(--text); }
  .center-box { max-width: 380px; margin: 12vh auto; background: var(--card); padding: 28px; border-radius: 12px; border: 1px solid var(--border); box-shadow: 0 10px 30px rgba(0,0,0,.06); }
  h1, h2, h3 { margin: 0 0 14px; }
  .muted { color: var(--muted); font-size: 13px; }
  .field { margin-bottom: 14px; }
  .field label { display: block; font-size: 13px; color: var(--muted); margin-bottom: 5px; }
  input, select { width: 100%; padding: 9px 11px; border: 1px solid var(--border); border-radius: 7px; font-size: 14px; outline: none; }
  input:focus, select:focus { border-color: var(--accent); }
  button { padding: 8px 14px; border: none; border-radius: 7px; cursor: pointer; font-size: 13px; font-weight: 500; }
  .btn-primary { background: var(--accent); color: #fff; }
  .btn-primary:hover { background: var(--accent-h); }
  .btn-danger { background: var(--danger); color: #fff; }
  .btn-ghost { background: #eef2f7; color: var(--text); }
  .btn-sm { padding: 4px 9px; font-size: 12px; }
  .topbar { background: var(--card); border-bottom: 1px solid var(--border); padding: 14px 24px; display: flex; justify-content: space-between; align-items: center; }
  .wrap { max-width: 1180px; margin: 22px auto; padding: 0 18px; }
  .stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; margin-bottom: 18px; }
  .stat-card { background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 16px; }
  .stat-val { font-size: 24px; font-weight: 700; margin-top: 6px; }
  .tabs { display: flex; gap: 10px; margin-bottom: 14px; }
  .tab { padding: 8px 16px; border-radius: 8px; background: #e5e7eb; color: var(--text); }
  .tab.active { background: var(--accent); color: #fff; }
  .panel { background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 18px; }
  .toolbar { display: flex; justify-content: space-between; align-items: center; margin-bottom: 12px; gap: 10px; flex-wrap: wrap; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th, td { text-align: left; padding: 10px 8px; border-bottom: 1px solid var(--border); }
  th { color: var(--muted); font-weight: 600; background: #fafafa; }
  .pill { display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 12px; font-weight: 500; }
  .pill-ok { background: var(--ok-bg); color: var(--ok); }
  .pill-off { background: #f3f4f6; color: var(--muted); }
  .pill-ban { background: var(--danger-bg); color: var(--danger); }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .err { color: var(--danger); font-size: 13px; margin-top: 8px; }
  .hidden { display: none !important; }
  .modal-bg { position: fixed; inset: 0; background: rgba(0,0,0,.38); display: flex; align-items: center; justify-content: center; z-index: 99; }
  .modal { background: var(--card); width: 400px; max-width: 92vw; border-radius: 12px; padding: 22px; box-shadow: 0 20px 50px rgba(0,0,0,.2); }
</style>
</head>
<body>
  <div id="loginView" class="center-box">
    <h2>RemoteControl 管理后台</h2>
    <p class="muted">请使用管理员账号登录（默认用户名：admin）</p>
    <div class="field"><label>用户名</label><input id="loginUser" value="admin" autocomplete="username"></div>
    <div class="field"><label>密码</label><input id="loginPass" type="password" autocomplete="current-password"></div>
    <button class="btn-primary" style="width:100%" onclick="doLogin()">登录</button>
    <div id="loginErr" class="err"></div>
  </div>

  <div id="appView" class="hidden">
    <div class="topbar">
      <div><strong>RemoteControl 服务端管理后台</strong> <span id="meBadge" class="muted"></span></div>
      <div class="actions">
        <button class="btn-ghost" onclick="refreshAll()">刷新</button>
        <button class="btn-ghost" onclick="logout()">退出登录</button>
      </div>
    </div>
    <div class="wrap">
      <div class="stats">
        <div class="stat-card"><div class="muted">在线设备</div><div id="stOnline" class="stat-val">-</div></div>
        <div class="stat-card"><div class="muted">注册用户</div><div id="stUsers" class="stat-val">-</div></div>
        <div class="stat-card"><div class="muted">活跃中继</div><div id="stRelays" class="stat-val">-</div></div>
        <div class="stat-card"><div class="muted">已拦截扫描 IP</div><div id="stBanned" class="stat-val">-</div></div>
        <div class="stat-card"><div class="muted">运行时长</div><div id="stUptime" class="stat-val">-</div></div>
      </div>

      <div class="tabs">
        <button id="tabUsersBtn" class="tab active" onclick="switchTab('users')">用户管理</button>
        <button id="tabDevicesBtn" class="tab" onclick="switchTab('devices')">设备管理</button>
      </div>

      <div id="usersPanel" class="panel">
        <div class="toolbar">
          <h3 style="margin:0">用户列表</h3>
          <button class="btn-primary" onclick="openCreateUser()">+ 新增用户</button>
        </div>
        <table>
          <thead><tr><th>用户名</th><th>角色</th><th>状态</th><th>备注</th><th>操作</th></tr></thead>
          <tbody id="usersBody"></tbody>
        </table>
      </div>

      <div id="devicesPanel" class="panel hidden">
        <div class="toolbar">
          <h3 style="margin:0">设备列表（在线 + 历史）</h3>
          <span class="muted">支持强制踢下线、禁用封禁与归属修改</span>
        </div>
        <table>
          <thead><tr><th>识别码</th><th>设备名称</th><th>归属用户</th><th>在线状态</th><th>账号权限</th><th>公网地址</th><th>备注</th><th>操作</th></tr></thead>
          <tbody id="devicesBody"></tbody>
        </table>
      </div>
    </div>
  </div>

  <div id="modalBg" class="modal-bg hidden">
    <div class="modal">
      <h3 id="modalTitle"></h3>
      <div id="modalBody"></div>
      <div id="modalErr" class="err"></div>
      <div class="actions" style="justify-content:flex-end;margin-top:16px">
        <button class="btn-ghost" onclick="closeModal()">取消</button>
        <button class="btn-primary" id="modalOkBtn">确认</button>
      </div>
    </div>
  </div>

<script>
let TOKEN = sessionStorage.getItem('rc_admin_token') || '';
let CURRENT_USER = '';

async function api(method, path, body) {
  const headers = { 'Content-Type': 'application/json' };
  if (TOKEN) headers['Authorization'] = 'Bearer ' + TOKEN;
  const res = await fetch(path, { method, headers, body: body ? JSON.stringify(body) : undefined });
  const data = await res.json();
  if (res.status === 401 || data.code === 401) { logout(); throw new Error(data.msg || '未授权'); }
  if (data.code !== 200) throw new Error(data.msg || '操作失败');
  return data.data;
}

async function doLogin() {
  const username = document.getElementById('loginUser').value.trim();
  const password = document.getElementById('loginPass').value;
  document.getElementById('loginErr').textContent = '';
  try {
    const res = await api('POST', '/api/auth/login', { username, password });
    if (res.role !== 'admin') throw new Error('仅管理员账号可登录后台');
    TOKEN = res.accessToken;
    CURRENT_USER = res.username;
    sessionStorage.setItem('rc_admin_token', TOKEN);
    showApp();
  } catch (e) {
    document.getElementById('loginErr').textContent = e.message;
  }
}

function logout() {
  TOKEN = '';
  sessionStorage.removeItem('rc_admin_token');
  document.getElementById('appView').classList.add('hidden');
  document.getElementById('loginView').classList.remove('hidden');
}

function showApp() {
  document.getElementById('loginView').classList.add('hidden');
  document.getElementById('appView').classList.remove('hidden');
  document.getElementById('meBadge').textContent = ' · 当前账号：' + (CURRENT_USER || 'admin');
  refreshAll();
}

function switchTab(t) {
  document.getElementById('usersPanel').classList.toggle('hidden', t !== 'users');
  document.getElementById('devicesPanel').classList.toggle('hidden', t !== 'devices');
  document.getElementById('tabUsersBtn').classList.toggle('active', t === 'users');
  document.getElementById('tabDevicesBtn').classList.toggle('active', t === 'devices');
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
}

async function refreshAll() {
  try {
    const [st, users, devs] = await Promise.all([
      api('GET', '/api/server/status'),
      api('GET', '/api/admin/users'),
      api('GET', '/api/admin/devices')
    ]);
    document.getElementById('stOnline').textContent = st.onlineDeviceCount;
    document.getElementById('stUsers').textContent = users.length;
    document.getElementById('stRelays').textContent = st.activeRelayCount;
    document.getElementById('stBanned').textContent = st.bannedIpCount ?? 0;
    const h = Math.floor(st.uptimeSeconds / 3600), m = Math.floor((st.uptimeSeconds % 3600) / 60);
    document.getElementById('stUptime').textContent = `${h}h ${m}m`;

    document.getElementById('usersBody').innerHTML = users.map(u => `
      <tr>
        <td><strong>${esc(u.username)}</strong></td>
        <td>${u.role === 'admin' ? '<span class="pill pill-ok">管理员</span>' : '<span class="pill pill-off">普通用户</span>'}</td>
        <td>${u.enabled ? '<span class="pill pill-ok">正常</span>' : '<span class="pill pill-ban">已禁用</span>'}</td>
        <td>${esc(u.remark)}</td>
        <td class="actions">
          <button class="btn-ghost btn-sm" onclick="openEditUser('${esc(u.username)}','${esc(u.remark)}',${u.enabled})">修改</button>
          ${u.username !== 'admin' ? `<button class="btn-danger btn-sm" onclick="delUser('${esc(u.username)}')">删除</button>` : ''}
        </td>
      </tr>`).join('');

    document.getElementById('devicesBody').innerHTML = devs.map(d => `
      <tr>
        <td><strong>${esc(d.deviceId)}</strong></td>
        <td>${esc(d.deviceName)}</td>
        <td>${esc(d.ownerUsername)}</td>
        <td>${d.online ? '<span class="pill pill-ok">在线</span>' : '<span class="pill pill-off">离线</span>'}</td>
        <td>${d.enabled ? '<span class="pill pill-ok">允许</span>' : '<span class="pill pill-ban">已封禁</span>'}</td>
        <td>${esc(d.publicTcpAddr || d.lastPublicIp || '-')}</td>
        <td>${esc(d.remark)}</td>
        <td class="actions">
          ${d.online ? `<button class="btn-ghost btn-sm" onclick="kickDev('${esc(d.deviceId)}')">踢下线</button>` : ''}
          <button class="btn-ghost btn-sm" onclick="openEditDev('${esc(d.deviceId)}','${esc(d.ownerUsername)}','${esc(d.remark)}',${d.enabled})">编辑</button>
          <button class="btn-danger btn-sm" onclick="delDev('${esc(d.deviceId)}')">删除</button>
        </td>
      </tr>`).join('');
  } catch (e) { console.error(e); }
}

function openModal(title, html, onOk) {
  document.getElementById('modalTitle').textContent = title;
  document.getElementById('modalBody').innerHTML = html;
  document.getElementById('modalErr').textContent = '';
  document.getElementById('modalOkBtn').onclick = async () => {
    try { await onOk(); closeModal(); refreshAll(); }
    catch (e) { document.getElementById('modalErr').textContent = e.message; }
  };
  document.getElementById('modalBg').classList.remove('hidden');
}
function closeModal() { document.getElementById('modalBg').classList.add('hidden'); }

function openCreateUser() {
  openModal('新增用户', `
    <div class="field"><label>用户名（2~32位字母/数字）</label><input id="mUser"></div>
    <div class="field"><label>初始密码（6~64位）</label><input id="mPwd" type="password"></div>
    <div class="field"><label>角色</label><select id="mRole"><option value="user">普通用户</option><option value="admin">管理员</option></select></div>
    <div class="field"><label>备注</label><input id="mRemark"></div>
  `, () => api('POST', '/api/admin/users', {
    username: document.getElementById('mUser').value.trim(),
    password: document.getElementById('mPwd').value,
    role: document.getElementById('mRole').value,
    remark: document.getElementById('mRemark').value
  }));
}

function openEditUser(username, remark, enabled) {
  openModal('修改用户：' + username, `
    <div class="field"><label>新密码（留空则不修改）</label><input id="mPwd" type="password"></div>
    <div class="field"><label>状态</label><select id="mEn" ${username==='admin'?'disabled':''}><option value="true" ${enabled?'selected':''}>启用</option><option value="false" ${!enabled?'selected':''}>禁用并踢下线</option></select></div>
    <div class="field"><label>备注</label><input id="mRemark" value="${esc(remark)}"></div>
  `, () => api('PUT', '/api/admin/users/' + encodeURIComponent(username), {
    password: document.getElementById('mPwd').value || null,
    enabled: document.getElementById('mEn').value === 'true',
    remark: document.getElementById('mRemark').value
  }));
}

async function delUser(username) {
  if (!confirm('确认删除用户 ' + username + '？其在线设备将被立即断开。')) return;
  await api('DELETE', '/api/admin/users/' + encodeURIComponent(username));
  refreshAll();
}

function openEditDev(deviceId, owner, remark, enabled) {
  openModal('编辑设备：' + deviceId, `
    <div class="field"><label>归属用户名</label><input id="mOwner" value="${esc(owner)}"></div>
    <div class="field"><label>设备状态</label><select id="mEn"><option value="true" ${enabled?'selected':''}>允许上线</option><option value="false" ${!enabled?'selected':''}>封禁并踢下线</option></select></div>
    <div class="field"><label>备注</label><input id="mRemark" value="${esc(remark)}"></div>
  `, () => api('PUT', '/api/admin/devices/' + encodeURIComponent(deviceId), {
    ownerUsername: document.getElementById('mOwner').value.trim(),
    enabled: document.getElementById('mEn').value === 'true',
    remark: document.getElementById('mRemark').value
  }));
}

async function kickDev(deviceId) {
  await api('POST', '/api/admin/devices/' + encodeURIComponent(deviceId) + '/kick', {});
  refreshAll();
}

async function delDev(deviceId) {
  if (!confirm('确认删除设备记录 ' + deviceId + '？')) return;
  await api('DELETE', '/api/admin/devices/' + encodeURIComponent(deviceId));
  refreshAll();
}

document.getElementById('loginPass').addEventListener('keydown', e => { if (e.key === 'Enter') doLogin(); });
if (TOKEN) {
  api('GET', '/api/auth/me').then(me => { CURRENT_USER = me.username; showApp(); }).catch(() => logout());
}
</script>
</body>
</html>
"##;
