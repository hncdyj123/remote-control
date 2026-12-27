import 'package:flutter_test/flutter_test.dart';
import 'package:rc_mobile/controllers/rc_controller.dart';
import 'package:rc_mobile/models/custom_shortcut.dart';

void main() {
  test('ShortcutVkCatalog maps every selectable key to a Windows VK code', () {
    final allKeys = <String>[
      ...ShortcutVkCatalog.modifiers,
      ...ShortcutVkCatalog.alphaKeys,
      ...ShortcutVkCatalog.functionKeys,
      ...ShortcutVkCatalog.navKeys,
      ...ShortcutVkCatalog.numSymKeys,
    ];
    for (final key in allKeys) {
      expect(
        ShortcutVkCatalog.vkForKey(key),
        isNotNull,
        reason: 'Missing VK mapping for key "$key"',
      );
    }
    expect(ShortcutVkCatalog.vkForKey('Ctrl'), 0x11);
    expect(ShortcutVkCatalog.vkForKey('Win'), 0x5B);
    expect(ShortcutVkCatalog.vkForKey('F12'), 0x7B);
    expect(ShortcutVkCatalog.vkForKey('/'), 0xBF);
  });

  test('CustomShortcut formats single combo and multi-step macro correctly', () {
    const single = CustomShortcut(
      id: 't1',
      label: '截图',
      category: '我的',
      steps: [ShortcutStep(mods: ['Win', 'Shift'], key: 'S')],
    );
    expect(single.isMacro, isFalse);
    expect(single.formula, 'Win+Shift+S');
    expect(single.displayTitle, '截图');
    expect(single.showFormulaSubtitle, isTrue);
    expect(single.matchesCategory('全部'), isTrue);
    expect(single.matchesCategory('我的'), isTrue);
    expect(single.matchesCategory('开发'), isFalse);

    const macro = CustomShortcut(
      id: 't2',
      label: '全选复制',
      category: '我的',
      steps: [
        ShortcutStep(mods: ['Ctrl'], key: 'A'),
        ShortcutStep(mods: ['Ctrl'], key: 'C'),
      ],
    );
    expect(macro.isMacro, isTrue);
    expect(macro.formula, 'Ctrl+A → Ctrl+C');
  });

  test('CustomShortcutStore round-trips JSON and handles invalid input', () {
    final original = [
      const CustomShortcut(
        id: 'c1',
        label: '微信截图',
        category: '常用',
        custom: true,
        steps: [ShortcutStep(mods: ['Alt'], key: 'A')],
      ),
      const CustomShortcut(
        id: 'c2',
        label: '保存并关闭',
        category: '办公',
        custom: true,
        steps: [
          ShortcutStep(mods: ['Ctrl'], key: 'S'),
          ShortcutStep(mods: ['Ctrl'], key: 'W'),
        ],
      ),
    ];

    final encoded = CustomShortcutStore.encodeJson(original);
    final decoded = CustomShortcutStore.decodeJson(encoded);
    expect(decoded.length, 2);
    expect(decoded[0].id, 'c1');
    expect(decoded[0].formula, 'Alt+A');
    expect(decoded[1].isMacro, isTrue);
    expect(decoded[1].formula, 'Ctrl+S → Ctrl+W');

    // Invalid or empty JSON falls back to defaults
    expect(CustomShortcutStore.decodeJson('not-json').length,
        CustomShortcut.defaults().length);
    expect(CustomShortcutStore.decodeJson('{"items":[]}').length,
        CustomShortcut.defaults().length);
  });

  test('RcController manages custom shortcuts CRUD and reorder', () {
    final ctrl = RcController();
    final initialCount = ctrl.shortcuts.length;
    expect(initialCount, greaterThan(5));

    const added = CustomShortcut(
      id: 'user_test_1',
      label: '命令面板',
      category: '开发',
      steps: [ShortcutStep(mods: ['Ctrl', 'Shift'], key: 'P')],
    );
    ctrl.addShortcut(added);
    expect(ctrl.shortcuts.first.id, 'user_test_1');
    expect(ctrl.shortcuts.length, initialCount + 1);

    ctrl.updateShortcut(added.copyWith(label: 'VSCode命令'));
    expect(ctrl.shortcuts.first.label, 'VSCode命令');

    ctrl.reorderShortcut(0, 3);
    expect(ctrl.shortcuts[2].id, 'user_test_1');

    ctrl.deleteShortcut('user_test_1');
    expect(ctrl.shortcuts.length, initialCount);

    ctrl.resetShortcutsToDefaults();
    expect(ctrl.shortcuts.length, CustomShortcut.defaults().length);
    ctrl.dispose();
  });
}
