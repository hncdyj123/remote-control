/**
 * Custom shortcuts & multi-step macros store (Scheme A, aligned with client-mobile).
 */

export const MODIFIERS = ['Ctrl', 'Alt', 'Shift', 'Win'];
export const FILTER_CATEGORIES = ['全部', '我的', '常用', '办公', '开发'];
export const EDITABLE_CATEGORIES = ['我的', '常用', '办公', '开发'];

export const ALPHA_KEYS = [
  'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P',
  'A', 'S', 'D', 'F', 'G', 'H', 'J', 'K', 'L',
  'Z', 'X', 'C', 'V', 'B', 'N', 'M',
];
export const FN_KEYS = ['F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7', 'F8', 'F9', 'F10', 'F11', 'F12'];
export const NAV_KEYS = [
  'Esc', 'Tab', 'Enter', 'BS', 'Del', 'Space',
  'Ins', 'Home', 'End', 'PgUp', 'PgDn', 'PrtSc',
  '↑', '↓', '←', '→',
];
export const NUMSYM_KEYS = [
  '1', '2', '3', '4', '5', '6', '7', '8', '9', '0',
  '-', '=', '[', ']', ';', "'", ',', '.', '/', '`', '\\',
];

export const KEY_TO_VK = {
  Ctrl: 0x11, Alt: 0x12, Shift: 0x10, Win: 0x5B,
  BS: 0x08, Tab: 0x09, Enter: 0x0D, Esc: 0x1B, Space: 0x20,
  PgUp: 0x21, PgDn: 0x22, End: 0x23, Home: 0x24,
  '←': 0x25, '↑': 0x26, '→': 0x27, '↓': 0x28,
  PrtSc: 0x2C, Ins: 0x2D, Del: 0x2E,
  ';': 0xBA, '=': 0xBB, ',': 0xBC, '-': 0xBD, '.': 0xBE,
  '/': 0xBF, '`': 0xC0, '[': 0xDB, '\\': 0xDC, ']': 0xDD, "'": 0xDE,
};
for (let c = 65; c <= 90; c++) KEY_TO_VK[String.fromCharCode(c)] = c;
for (let d = 0; d <= 9; d++) KEY_TO_VK[String(d)] = 0x30 + d;
for (let f = 1; f <= 12; f++) KEY_TO_VK[`F${f}`] = 0x6F + f;

// Browser KeyboardEvent.code / key -> Windows VK mapping (for desktop browsers)
export function domEventToWinVk(ev) {
  const code = ev.code || '';
  if (/^Key[A-Z]$/.test(code)) return code.charCodeAt(3);
  if (/^Digit[0-9]$/.test(code)) return 0x30 + Number(code[5]);
  if (/^F([1-9]|1[0-2])$/.test(code)) return 0x6F + Number(code.slice(1));
  const map = {
    Backspace: 0x08, Tab: 0x09, Enter: 0x0D, NumpadEnter: 0x0D,
    ShiftLeft: 0x10, ShiftRight: 0x10, ControlLeft: 0x11, ControlRight: 0x11,
    AltLeft: 0x12, AltRight: 0x12, Pause: 0x13, CapsLock: 0x14, Escape: 0x1B,
    Space: 0x20, PageUp: 0x21, PageDown: 0x22, End: 0x23, Home: 0x24,
    ArrowLeft: 0x25, ArrowUp: 0x26, ArrowRight: 0x27, ArrowDown: 0x28,
    PrintScreen: 0x2C, Insert: 0x2D, Delete: 0x2E, MetaLeft: 0x5B, MetaRight: 0x5C,
    Semicolon: 0xBA, Equal: 0xBB, Comma: 0xBC, Minus: 0xBD, Period: 0xBE,
    Slash: 0xBF, Backquote: 0xC0, BracketLeft: 0xDB, Backslash: 0xDC,
    BracketRight: 0xDD, Quote: 0xDE,
  };
  return map[code] ?? null;
}

export const PRESET_TEMPLATES = [
  { label: '系统截图', category: '常用', steps: [{ mods: ['Win', 'Shift'], key: 'S' }] },
  { label: '任务管理', category: '常用', steps: [{ mods: ['Ctrl', 'Shift'], key: 'Esc' }] },
  { label: '文件资源', category: '常用', steps: [{ mods: ['Win'], key: 'E' }] },
  { label: '运行窗口', category: '常用', steps: [{ mods: ['Win'], key: 'R' }] },
  { label: '锁屏', category: '常用', steps: [{ mods: ['Win'], key: 'L' }] },
  { label: '微信截图', category: '常用', steps: [{ mods: ['Alt'], key: 'A' }] },
  { label: '保存', category: '办公', steps: [{ mods: ['Ctrl'], key: 'S' }] },
  { label: '查找', category: '办公', steps: [{ mods: ['Ctrl'], key: 'F' }] },
  { label: '关标签页', category: '办公', steps: [{ mods: ['Ctrl'], key: 'W' }] },
  { label: '恢复标签', category: '办公', steps: [{ mods: ['Ctrl', 'Shift'], key: 'T' }] },
  { label: '命令面板', category: '开发', steps: [{ mods: ['Ctrl', 'Shift'], key: 'P' }] },
  { label: '全局搜索', category: '开发', steps: [{ mods: ['Ctrl', 'Shift'], key: 'F' }] },
  { label: '开发者F12', category: '开发', steps: [{ mods: [], key: 'F12' }] },
  { label: '全选并复制', category: '我的', steps: [{ mods: ['Ctrl'], key: 'A' }, { mods: ['Ctrl'], key: 'C' }] },
];

export function defaultShortcuts() {
  return [
    { id: 'u1', label: '截图', category: '我的', custom: true, steps: [{ mods: ['Win', 'Shift'], key: 'S' }] },
    { id: 'u2', label: '任务管理', category: '我的', custom: true, steps: [{ mods: ['Ctrl', 'Shift'], key: 'Esc' }] },
    { id: 'u3', label: '全选复制', category: '我的', custom: true, steps: [{ mods: ['Ctrl'], key: 'A' }, { mods: ['Ctrl'], key: 'C' }] },
    { id: 's1', label: '复制', category: '常用', custom: false, steps: [{ mods: ['Ctrl'], key: 'C' }] },
    { id: 's2', label: '粘贴', category: '常用', custom: false, steps: [{ mods: ['Ctrl'], key: 'V' }] },
    { id: 's3', label: '剪切', category: '常用', custom: false, steps: [{ mods: ['Ctrl'], key: 'X' }] },
    { id: 's4', label: '撤销', category: '常用', custom: false, steps: [{ mods: ['Ctrl'], key: 'Z' }] },
    { id: 's5', label: '切窗口', category: '常用', custom: false, steps: [{ mods: ['Alt'], key: 'Tab' }] },
    { id: 's6', label: '回桌面', category: '常用', custom: false, steps: [{ mods: ['Win'], key: 'D' }] },
    { id: 's7', label: '保存', category: '办公', custom: false, steps: [{ mods: ['Ctrl'], key: 'S' }] },
    { id: 's8', label: '查找', category: '办公', custom: false, steps: [{ mods: ['Ctrl'], key: 'F' }] },
    { id: 's9', label: '关窗口', category: '办公', custom: false, steps: [{ mods: ['Alt'], key: 'F4' }] },
    { id: 's10', label: '刷新', category: '办公', custom: false, steps: [{ mods: [], key: 'F5' }] },
    { id: 'd1', label: '命令面板', category: '开发', custom: true, steps: [{ mods: ['Ctrl', 'Shift'], key: 'P' }] },
    { id: 'd2', label: '注释行', category: '开发', custom: true, steps: [{ mods: ['Ctrl'], key: '/' }] },
    { id: 'd3', label: 'F12调试', category: '开发', custom: false, steps: [{ mods: [], key: 'F12' }] },
    { id: 'cad', label: 'Ctrl+Alt+Del', category: '常用', custom: false, danger: true, special: 'CAD', steps: [{ mods: ['Ctrl', 'Alt'], key: 'Del' }] },
  ];
}

export function formatStep(st) {
  return [...(st.mods || []), ...(st.key ? [st.key] : [])].join('+');
}

export function formatFormula(sc) {
  return (sc.steps || []).map(formatStep).join(' → ');
}

const STORAGE_KEY = 'rc_web_shortcuts_v1';

export function loadShortcuts() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaultShortcuts();
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.length > 0) return parsed;
  } catch {
    // Fallback
  }
  return defaultShortcuts();
}

export function saveShortcuts(items) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(items));
  } catch {
    // Ignore storage quota errors
  }
}

export async function executeShortcut(client, sc) {
  if (sc.special === 'CAD') {
    client.sendCtrlAltDel();
    return;
  }
  const steps = sc.steps || [];
  if (steps.length === 1) {
    const only = steps[0];
    if ((only.mods || []).length === 1 && only.mods[0] === 'Win' && String(only.key).toUpperCase() === 'L') {
      client.sendLockScreen();
      return;
    }
  }
  for (let i = 0; i < steps.length; i++) {
    const st = steps[i];
    const modVks = (st.mods || []).map((m) => KEY_TO_VK[m]).filter((v) => v != null);
    const mainVk = st.key ? KEY_TO_VK[st.key] : null;
    if (mainVk != null) {
      if (modVks.length === 0) client.sendKeyTap(mainVk);
      else client.sendCombo(modVks, mainVk);
    } else if (modVks.length > 0) {
      if (modVks.length === 1) client.sendKeyTap(modVks[0]);
      else client.sendCombo(modVks.slice(0, -1), modVks[modVks.length - 1]);
    }
    if (i + 1 < steps.length) {
      await new Promise((r) => setTimeout(r, 45));
    }
  }
}
