import 'dart:convert';
import 'dart:io';

/// Complete Windows Virtual-Key (VK) lookup table for mobile custom shortcuts.
class ShortcutVkCatalog {
  ShortcutVkCatalog._();

  static const List<String> modifiers = ['Ctrl', 'Alt', 'Shift', 'Win'];

  static const List<String> alphaKeys = [
    'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P',
    'A', 'S', 'D', 'F', 'G', 'H', 'J', 'K', 'L',
    'Z', 'X', 'C', 'V', 'B', 'N', 'M',
  ];

  static const List<String> functionKeys = [
    'F1', 'F2', 'F3', 'F4', 'F5', 'F6',
    'F7', 'F8', 'F9', 'F10', 'F11', 'F12',
  ];

  static const List<String> navKeys = [
    'Esc', 'Tab', 'Enter', 'BS', 'Del', 'Space',
    'Ins', 'Home', 'End', 'PgUp', 'PgDn', 'PrtSc',
    '↑', '↓', '←', '→',
  ];

  static const List<String> numSymKeys = [
    '1', '2', '3', '4', '5', '6', '7', '8', '9', '0',
    '-', '=', '[', ']', ';', "'", ',', '.', '/', '`', '\\',
  ];

  static const Map<String, int> keyToVk = {
    // Modifiers
    'Ctrl': 0x11,
    'Alt': 0x12,
    'Shift': 0x10,
    'Win': 0x5B,
    // Control & Navigation
    'BS': 0x08,
    'Tab': 0x09,
    'Enter': 0x0D,
    'Esc': 0x1B,
    'Space': 0x20,
    'PgUp': 0x21,
    'PgDn': 0x22,
    'End': 0x23,
    'Home': 0x24,
    '←': 0x25,
    '↑': 0x26,
    '→': 0x27,
    '↓': 0x28,
    'PrtSc': 0x2C,
    'Ins': 0x2D,
    'Del': 0x2E,
    // Digits 0-9
    '0': 0x30,
    '1': 0x31,
    '2': 0x32,
    '3': 0x33,
    '4': 0x34,
    '5': 0x35,
    '6': 0x36,
    '7': 0x37,
    '8': 0x38,
    '9': 0x39,
    // Letters A-Z
    'A': 0x41,
    'B': 0x42,
    'C': 0x43,
    'D': 0x44,
    'E': 0x45,
    'F': 0x46,
    'G': 0x47,
    'H': 0x48,
    'I': 0x49,
    'J': 0x4A,
    'K': 0x4B,
    'L': 0x4C,
    'M': 0x4D,
    'N': 0x4E,
    'O': 0x4F,
    'P': 0x50,
    'Q': 0x51,
    'R': 0x52,
    'S': 0x53,
    'T': 0x54,
    'U': 0x55,
    'V': 0x56,
    'W': 0x57,
    'X': 0x58,
    'Y': 0x59,
    'Z': 0x5A,
    // Function keys F1-F12
    'F1': 0x70,
    'F2': 0x71,
    'F3': 0x72,
    'F4': 0x73,
    'F5': 0x74,
    'F6': 0x75,
    'F7': 0x76,
    'F8': 0x77,
    'F9': 0x78,
    'F10': 0x79,
    'F11': 0x7A,
    'F12': 0x7B,
    // OEM Symbols (US layout)
    ';': 0xBA,
    '=': 0xBB,
    ',': 0xBC,
    '-': 0xBD,
    '.': 0xBE,
    '/': 0xBF,
    '`': 0xC0,
    '[': 0xDB,
    '\\': 0xDC,
    ']': 0xDD,
    "'": 0xDE,
  };

  static int? vkForKey(String keyName) => keyToVk[keyName];
}

class ShortcutStep {
  final List<String> mods;
  final String key;

  const ShortcutStep({
    this.mods = const [],
    required this.key,
  });

  bool get isValid =>
      (key.isNotEmpty && ShortcutVkCatalog.vkForKey(key) != null) ||
      mods.any((m) => ShortcutVkCatalog.vkForKey(m) != null);

  String get displayText {
    final parts = <String>[
      ...mods,
      if (key.isNotEmpty) key,
    ];
    return parts.join('+');
  }

  List<int> get modifierVks => mods
      .map(ShortcutVkCatalog.vkForKey)
      .whereType<int>()
      .toList(growable: false);

  int? get keyVk => key.isEmpty ? null : ShortcutVkCatalog.vkForKey(key);

  Map<String, dynamic> toJson() => {
        'mods': mods,
        'key': key,
      };

  factory ShortcutStep.fromJson(Map<String, dynamic> json) {
    final rawMods = json['mods'];
    final modsList = rawMods is List
        ? rawMods
            .map((e) => e.toString())
            .where((m) => ShortcutVkCatalog.modifiers.contains(m))
            .toList()
        : <String>[];
    return ShortcutStep(
      mods: modsList,
      key: (json['key'] ?? '').toString(),
    );
  }
}

class CustomShortcut {
  static const List<String> filterCategories = ['全部', '我的', '常用', '办公', '开发'];
  static const List<String> editableCategories = ['我的', '常用', '办公', '开发'];

  final String id;
  final String label;
  final String category;
  final bool custom;
  final bool danger;
  final String? special; // e.g., 'CAD' for Ctrl+Alt+Del SAS
  final List<ShortcutStep> steps;

  const CustomShortcut({
    required this.id,
    required this.label,
    required this.category,
    this.custom = true,
    this.danger = false,
    this.special,
    required this.steps,
  });

  bool get isMacro => steps.length > 1;

  String get formula => steps.map((s) => s.displayText).join(' → ');

  String get displayTitle => label.trim().isNotEmpty ? label.trim() : formula;

  bool get showFormulaSubtitle =>
      label.trim().isNotEmpty && label.trim() != formula && special == null;

  bool matchesCategory(String activeCat) {
    if (activeCat == '全部') return true;
    if (activeCat == '我的') return custom || category == '我的';
    return category == activeCat;
  }

  CustomShortcut copyWith({
    String? id,
    String? label,
    String? category,
    bool? custom,
    bool? danger,
    String? special,
    List<ShortcutStep>? steps,
  }) {
    return CustomShortcut(
      id: id ?? this.id,
      label: label ?? this.label,
      category: category ?? this.category,
      custom: custom ?? this.custom,
      danger: danger ?? this.danger,
      special: special ?? this.special,
      steps: steps ?? this.steps,
    );
  }

  Map<String, dynamic> toJson() => {
        'id': id,
        'label': label,
        'category': category,
        'custom': custom,
        'danger': danger,
        if (special != null) 'special': special,
        'steps': steps.map((s) => s.toJson()).toList(),
      };

  factory CustomShortcut.fromJson(Map<String, dynamic> json) {
    final rawSteps = json['steps'];
    final parsedSteps = rawSteps is List
        ? rawSteps
            .whereType<Map<String, dynamic>>()
            .map(ShortcutStep.fromJson)
            .where((s) => s.isValid)
            .toList()
        : <ShortcutStep>[];
    final cat = (json['category'] ?? '我的').toString();
    return CustomShortcut(
      id: (json['id'] ?? '').toString(),
      label: (json['label'] ?? '').toString(),
      category: editableCategories.contains(cat) ? cat : '我的',
      custom: json['custom'] != false,
      danger: json['danger'] == true,
      special: json['special']?.toString(),
      steps: parsedSteps,
    );
  }

  static List<CustomShortcut> defaults() => const [
        CustomShortcut(
          id: 'u1',
          label: '截图',
          category: '我的',
          custom: true,
          steps: [ShortcutStep(mods: ['Win', 'Shift'], key: 'S')],
        ),
        CustomShortcut(
          id: 'u2',
          label: '任务管理',
          category: '我的',
          custom: true,
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'Esc')],
        ),
        CustomShortcut(
          id: 'u3',
          label: '全选复制',
          category: '我的',
          custom: true,
          steps: [
            ShortcutStep(mods: ['Ctrl'], key: 'A'),
            ShortcutStep(mods: ['Ctrl'], key: 'C'),
          ],
        ),
        CustomShortcut(
          id: 's1',
          label: '复制',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'C')],
        ),
        CustomShortcut(
          id: 's2',
          label: '粘贴',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'V')],
        ),
        CustomShortcut(
          id: 's3',
          label: '剪切',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'X')],
        ),
        CustomShortcut(
          id: 's4',
          label: '撤销',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'Z')],
        ),
        CustomShortcut(
          id: 's5',
          label: '切窗口',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Alt'], key: 'Tab')],
        ),
        CustomShortcut(
          id: 's6',
          label: '回桌面',
          category: '常用',
          custom: false,
          steps: [ShortcutStep(mods: ['Win'], key: 'D')],
        ),
        CustomShortcut(
          id: 's7',
          label: '保存',
          category: '办公',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'S')],
        ),
        CustomShortcut(
          id: 's8',
          label: '查找',
          category: '办公',
          custom: false,
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'F')],
        ),
        CustomShortcut(
          id: 's9',
          label: '关窗口',
          category: '办公',
          custom: false,
          steps: [ShortcutStep(mods: ['Alt'], key: 'F4')],
        ),
        CustomShortcut(
          id: 's10',
          label: '刷新',
          category: '办公',
          custom: false,
          steps: [ShortcutStep(mods: [], key: 'F5')],
        ),
        CustomShortcut(
          id: 'd1',
          label: '命令面板',
          category: '开发',
          custom: true,
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'P')],
        ),
        CustomShortcut(
          id: 'd2',
          label: '注释行',
          category: '开发',
          custom: true,
          steps: [ShortcutStep(mods: ['Ctrl'], key: '/')],
        ),
        CustomShortcut(
          id: 'd3',
          label: 'F12调试',
          category: '开发',
          custom: false,
          steps: [ShortcutStep(mods: [], key: 'F12')],
        ),
        CustomShortcut(
          id: 'cad',
          label: 'Ctrl+Alt+Del',
          category: '常用',
          custom: false,
          danger: true,
          special: 'CAD',
          steps: [ShortcutStep(mods: ['Ctrl', 'Alt'], key: 'Del')],
        ),
      ];

  static List<CustomShortcut> presetTemplates() => const [
        CustomShortcut(
          id: 'p_snip',
          label: '系统截图',
          category: '常用',
          steps: [ShortcutStep(mods: ['Win', 'Shift'], key: 'S')],
        ),
        CustomShortcut(
          id: 'p_taskmgr',
          label: '任务管理',
          category: '常用',
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'Esc')],
        ),
        CustomShortcut(
          id: 'p_explorer',
          label: '文件资源',
          category: '常用',
          steps: [ShortcutStep(mods: ['Win'], key: 'E')],
        ),
        CustomShortcut(
          id: 'p_run',
          label: '运行窗口',
          category: '常用',
          steps: [ShortcutStep(mods: ['Win'], key: 'R')],
        ),
        CustomShortcut(
          id: 'p_lock',
          label: '锁屏',
          category: '常用',
          steps: [ShortcutStep(mods: ['Win'], key: 'L')],
        ),
        CustomShortcut(
          id: 'p_wx_snip',
          label: '微信截图',
          category: '常用',
          steps: [ShortcutStep(mods: ['Alt'], key: 'A')],
        ),
        CustomShortcut(
          id: 'p_save',
          label: '保存',
          category: '办公',
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'S')],
        ),
        CustomShortcut(
          id: 'p_find',
          label: '查找',
          category: '办公',
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'F')],
        ),
        CustomShortcut(
          id: 'p_close_tab',
          label: '关标签页',
          category: '办公',
          steps: [ShortcutStep(mods: ['Ctrl'], key: 'W')],
        ),
        CustomShortcut(
          id: 'p_reopen_tab',
          label: '恢复标签',
          category: '办公',
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'T')],
        ),
        CustomShortcut(
          id: 'p_cmd_palette',
          label: '命令面板',
          category: '开发',
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'P')],
        ),
        CustomShortcut(
          id: 'p_global_find',
          label: '全局搜索',
          category: '开发',
          steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'F')],
        ),
        CustomShortcut(
          id: 'p_f12',
          label: '开发者F12',
          category: '开发',
          steps: [ShortcutStep(mods: [], key: 'F12')],
        ),
        CustomShortcut(
          id: 'p_copy_all',
          label: '全选并复制',
          category: '我的',
          steps: [
            ShortcutStep(mods: ['Ctrl'], key: 'A'),
            ShortcutStep(mods: ['Ctrl'], key: 'C'),
          ],
        ),
      ];
}

class CustomShortcutStore {
  static const int schemaVersion = 1;

  static String encodeJson(List<CustomShortcut> items) {
    return jsonEncode({
      'version': schemaVersion,
      'items': items.map((e) => e.toJson()).toList(),
    });
  }

  static List<CustomShortcut> decodeJson(String raw) {
    try {
      final decoded = jsonDecode(raw);
      final List<dynamic>? rawList;
      if (decoded is Map<String, dynamic> && decoded['items'] is List) {
        rawList = decoded['items'] as List<dynamic>;
      } else if (decoded is List) {
        rawList = decoded;
      } else {
        return CustomShortcut.defaults();
      }
      final parsed = rawList
          .whereType<Map<String, dynamic>>()
          .map(CustomShortcut.fromJson)
          .where((s) => s.id.isNotEmpty && (s.steps.isNotEmpty || s.special != null))
          .toList();
      if (parsed.isEmpty) {
        return CustomShortcut.defaults();
      }
      return parsed;
    } catch (_) {
      return CustomShortcut.defaults();
    }
  }

  static Future<List<CustomShortcut>> loadFromFile(File file) async {
    try {
      if (!await file.exists()) {
        return CustomShortcut.defaults();
      }
      final raw = await file.readAsString();
      if (raw.trim().isEmpty) {
        return CustomShortcut.defaults();
      }
      return decodeJson(raw);
    } catch (_) {
      return CustomShortcut.defaults();
    }
  }

  static Future<void> saveToFile(File file, List<CustomShortcut> items) async {
    try {
      if (!await file.parent.exists()) {
        await file.parent.create(recursive: true);
      }
      await file.writeAsString(encodeJson(items), flush: true);
    } catch (_) {
      // Ignore disk write failures gracefully
    }
  }
}
