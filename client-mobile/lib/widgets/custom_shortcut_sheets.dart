import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controllers/rc_controller.dart';
import '../models/custom_shortcut.dart';
import '../theme/app_theme.dart';

const Color _kIosSheetBg = Color(0xFF1C1C1E);
const Color _kIosGroupedBg = Color(0xFF2C2C2E);
const Color _kIosSegBg = Color(0x3D767680);
const Color _kIosSegActive = Color(0xFF636366);
const Color _kIosSeparator = Color(0x28FFFFFF);
const Color _kIosLabelSecondary = Color(0x99EBEBF5);
const Color _kIosPink = RcColors.accent;
const Color _kIosAmber = Color(0xFFFF9F0A);
const Color _kIosDanger = Color(0xFFFF453A);

/// Shows the iOS 18 style visual shortcut / macro builder bottom sheet.
Future<void> showCustomShortcutBuilderSheet(
  BuildContext context, {
  required RcController controller,
  CustomShortcut? editing,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(alpha: 0.56),
    builder: (ctx) => _ShortcutBuilderSheet(
      controller: controller,
      editing: editing,
    ),
  );
}

/// Shows the iOS 18 style shortcut manager bottom sheet (reorder, edit, delete, reset).
Future<void> showCustomShortcutManagerSheet(
  BuildContext context, {
  required RcController controller,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(alpha: 0.56),
    builder: (ctx) => _ShortcutManagerSheet(controller: controller),
  );
}

class _ShortcutBuilderSheet extends StatefulWidget {
  final RcController controller;
  final CustomShortcut? editing;

  const _ShortcutBuilderSheet({
    required this.controller,
    this.editing,
  });

  @override
  State<_ShortcutBuilderSheet> createState() => _ShortcutBuilderSheetState();
}

class _ShortcutBuilderSheetState extends State<_ShortcutBuilderSheet> {
  late bool _isMacro;
  late List<String> _selectedMods;
  late String _selectedKey;
  late List<ShortcutStep> _macroSteps;
  late String _category;
  late TextEditingController _labelCtrl;
  int _pickerTab = 0; // 0: A-Z, 1: F1-F12, 2: Nav, 3: Num/Sym

  @override
  void initState() {
    super.initState();
    final edit = widget.editing;
    if (edit != null) {
      _isMacro = edit.isMacro;
      final first = edit.steps.isNotEmpty
          ? edit.steps.first
          : const ShortcutStep(mods: ['Ctrl'], key: 'C');
      _selectedMods = List<String>.from(first.mods);
      _selectedKey = first.key;
      _macroSteps = edit.isMacro
          ? edit.steps
              .map((s) => ShortcutStep(mods: List<String>.from(s.mods), key: s.key))
              .toList()
          : <ShortcutStep>[];
      _category = CustomShortcut.editableCategories.contains(edit.category)
          ? edit.category
          : '我的';
      _labelCtrl = TextEditingController(text: edit.label);
    } else {
      _isMacro = false;
      _selectedMods = ['Win', 'Shift'];
      _selectedKey = 'S';
      _macroSteps = <ShortcutStep>[];
      _category = '我的';
      _labelCtrl = TextEditingController();
    }
  }

  @override
  void dispose() {
    _labelCtrl.dispose();
    super.dispose();
  }

  ShortcutStep get _draftStep => ShortcutStep(
        mods: List<String>.from(_selectedMods),
        key: _selectedKey,
      );

  bool get _canSave {
    if (_isMacro) {
      return _macroSteps.isNotEmpty || _draftStep.isValid;
    }
    return _draftStep.isValid;
  }

  String get _previewFormula {
    if (_isMacro) {
      if (_macroSteps.isEmpty) {
        return _draftStep.isValid ? _draftStep.displayText : '请先组合按键并加入步骤';
      }
      return _macroSteps.map((s) => s.displayText).join(' → ');
    }
    return _draftStep.isValid ? _draftStep.displayText : '请选择修饰键或主按键';
  }

  void _toggleMod(String mod) {
    HapticFeedback.selectionClick();
    setState(() {
      if (_selectedMods.contains(mod)) {
        _selectedMods.remove(mod);
      } else {
        _selectedMods.add(mod);
        // Keep canonical display order: Ctrl -> Alt -> Shift -> Win
        _selectedMods.sort(
          (a, b) => ShortcutVkCatalog.modifiers
              .indexOf(a)
              .compareTo(ShortcutVkCatalog.modifiers.indexOf(b)),
        );
      }
    });
  }

  void _selectKey(String key) {
    HapticFeedback.selectionClick();
    setState(() {
      _selectedKey = (_selectedKey == key) ? '' : key;
    });
  }

  void _appendCurrentStepToMacro() {
    final step = _draftStep;
    if (!step.isValid) return;
    if (_macroSteps.length >= 6) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          duration: Duration(milliseconds: 1200),
          content: Text('多步宏最多支持 6 个连续步骤'),
        ),
      );
      return;
    }
    HapticFeedback.lightImpact();
    setState(() {
      _macroSteps.add(step);
    });
  }

  void _applyPreset(CustomShortcut preset) {
    HapticFeedback.selectionClick();
    setState(() {
      _labelCtrl.text = preset.label;
      _category = preset.category;
      if (preset.isMacro) {
        _isMacro = true;
        _macroSteps = preset.steps
            .map((s) => ShortcutStep(mods: List<String>.from(s.mods), key: s.key))
            .toList();
        _selectedMods = List<String>.from(preset.steps.last.mods);
        _selectedKey = preset.steps.last.key;
      } else {
        _isMacro = false;
        _macroSteps = <ShortcutStep>[];
        final st = preset.steps.first;
        _selectedMods = List<String>.from(st.mods);
        _selectedKey = st.key;
      }
    });
  }

  void _save() {
    if (!_canSave) return;
    final steps = _isMacro
        ? (_macroSteps.isNotEmpty
            ? List<ShortcutStep>.from(_macroSteps)
            : <ShortcutStep>[_draftStep])
        : <ShortcutStep>[_draftStep];

    final formula = steps.map((s) => s.displayText).join(' → ');
    final label = _labelCtrl.text.trim().isNotEmpty
        ? _labelCtrl.text.trim()
        : formula;

    final edit = widget.editing;
    if (edit != null) {
      widget.controller.updateShortcut(
        edit.copyWith(
          label: label,
          category: _category,
          steps: steps,
        ),
      );
    } else {
      final newItem = CustomShortcut(
        id: 'custom_${DateTime.now().microsecondsSinceEpoch}',
        label: label,
        category: _category,
        custom: true,
        steps: steps,
      );
      widget.controller.addShortcut(newItem);
    }
    HapticFeedback.mediumImpact();
    Navigator.of(context).pop();
  }

  @override
  Widget build(BuildContext context) {
    final mq = MediaQuery.of(context);
    final isLandscape = mq.size.width > mq.size.height;
    final maxHeight = mq.size.height * (isLandscape ? 0.94 : 0.88);
    final maxWidth = isLandscape ? 600.0 : mq.size.width;

    return Align(
      alignment: Alignment.bottomCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: maxHeight, maxWidth: maxWidth),
        child: Container(
          decoration: BoxDecoration(
            color: _kIosSheetBg,
            borderRadius: isLandscape
                ? BorderRadius.circular(26)
                : const BorderRadius.vertical(top: Radius.circular(28)),
            border: Border.all(color: _kIosSeparator, width: 0.8),
          ),
          margin: isLandscape
              ? const EdgeInsets.only(bottom: 10)
              : EdgeInsets.zero,
          child: SafeArea(
            top: false,
            child: Padding(
              padding: EdgeInsets.only(bottom: mq.viewInsets.bottom),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  // Grabber
                  Container(
                    width: 38,
                    height: 4.5,
                    margin: const EdgeInsets.only(top: 8, bottom: 6),
                    decoration: BoxDecoration(
                      color: Colors.white.withValues(alpha: 0.28),
                      borderRadius: BorderRadius.circular(99),
                    ),
                  ),
                  // iOS 18 Navigation Bar
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 14),
                    child: Row(
                      children: [
                        TextButton(
                          onPressed: () => Navigator.of(context).pop(),
                          style: TextButton.styleFrom(
                            foregroundColor: _kIosLabelSecondary,
                            padding: const EdgeInsets.symmetric(horizontal: 6),
                            minimumSize: const Size(48, 36),
                          ),
                          child: const Text('取消', style: TextStyle(fontSize: 15)),
                        ),
                        Expanded(
                          child: Text(
                            widget.editing == null ? '新建快捷键' : '编辑快捷键',
                            textAlign: TextAlign.center,
                            style: const TextStyle(
                              color: Colors.white,
                              fontSize: 16,
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                        ),
                        TextButton(
                          onPressed: _canSave ? _save : null,
                          style: TextButton.styleFrom(
                            foregroundColor: _kIosPink,
                            disabledForegroundColor:
                                Colors.white.withValues(alpha: 0.28),
                            padding: const EdgeInsets.symmetric(horizontal: 6),
                            minimumSize: const Size(48, 36),
                          ),
                          child: const Text(
                            '保存',
                            style: TextStyle(
                              fontSize: 15,
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                  const Divider(height: 1, color: _kIosSeparator),
                  Flexible(
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.fromLTRB(16, 12, 16, 18),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          // Mode Segmented Control: Single vs Macro
                          _IosSegmentedControl(
                            items: const ['单次组合键', '多步连续宏'],
                            selectedIndex: _isMacro ? 1 : 0,
                            onChanged: (idx) {
                              HapticFeedback.selectionClick();
                              setState(() {
                                _isMacro = idx == 1;
                                if (_isMacro &&
                                    _macroSteps.isEmpty &&
                                    _draftStep.isValid) {
                                  _macroSteps = [_draftStep];
                                }
                              });
                            },
                          ),
                          const SizedBox(height: 12),

                          // Live Preview Card
                          Container(
                            width: double.infinity,
                            padding: const EdgeInsets.symmetric(
                              horizontal: 14,
                              vertical: 11,
                            ),
                            decoration: BoxDecoration(
                              color: (_isMacro ? _kIosAmber : _kIosPink)
                                  .withValues(alpha: 0.14),
                              borderRadius: BorderRadius.circular(14),
                              border: Border.all(
                                color: (_isMacro ? _kIosAmber : _kIosPink)
                                    .withValues(alpha: 0.45),
                              ),
                            ),
                            child: Row(
                              children: [
                                Icon(
                                  _isMacro ? Icons.bolt : Icons.keyboard,
                                  size: 18,
                                  color: _isMacro ? _kIosAmber : _kIosPink,
                                ),
                                const SizedBox(width: 8),
                                Expanded(
                                  child: Text(
                                    _previewFormula,
                                    style: const TextStyle(
                                      color: Colors.white,
                                      fontSize: 15,
                                      fontWeight: FontWeight.w700,
                                      letterSpacing: 0.2,
                                    ),
                                  ),
                                ),
                                if (_isMacro && _macroSteps.isNotEmpty)
                                  GestureDetector(
                                    onTap: () =>
                                        setState(() => _macroSteps.clear()),
                                    child: const Text(
                                      '清空',
                                      style: TextStyle(
                                        color: _kIosLabelSecondary,
                                        fontSize: 12,
                                      ),
                                    ),
                                  ),
                              ],
                            ),
                          ),

                          // Macro Steps Chain
                          if (_isMacro) ...[
                            const SizedBox(height: 8),
                            Row(
                              children: [
                                Expanded(
                                  child: _macroSteps.isEmpty
                                      ? const Text(
                                          '选择下方修饰键 + 主按键后，点右侧「加入步骤」',
                                          style: TextStyle(
                                            color: _kIosLabelSecondary,
                                            fontSize: 11.5,
                                          ),
                                        )
                                      : Wrap(
                                          spacing: 6,
                                          runSpacing: 6,
                                          children: [
                                            for (var i = 0;
                                                i < _macroSteps.length;
                                                i++)
                                              Container(
                                                padding:
                                                    const EdgeInsets.symmetric(
                                                  horizontal: 9,
                                                  vertical: 4,
                                                ),
                                                decoration: BoxDecoration(
                                                  color: _kIosAmber
                                                      .withValues(alpha: 0.22),
                                                  borderRadius:
                                                      BorderRadius.circular(8),
                                                  border: Border.all(
                                                    color: _kIosAmber
                                                        .withValues(alpha: 0.5),
                                                  ),
                                                ),
                                                child: Row(
                                                  mainAxisSize: MainAxisSize.min,
                                                  children: [
                                                    Text(
                                                      '${i + 1}. ${_macroSteps[i].displayText}',
                                                      style: const TextStyle(
                                                        color: Colors.white,
                                                        fontSize: 11.5,
                                                        fontWeight:
                                                            FontWeight.w600,
                                                      ),
                                                    ),
                                                    const SizedBox(width: 4),
                                                    GestureDetector(
                                                      onTap: () => setState(() {
                                                        _macroSteps.removeAt(i);
                                                      }),
                                                      child: const Icon(
                                                        Icons.close,
                                                        size: 13,
                                                        color: Colors.white70,
                                                      ),
                                                    ),
                                                  ],
                                                ),
                                              ),
                                          ],
                                        ),
                                ),
                                const SizedBox(width: 8),
                                FilledButton.tonal(
                                  onPressed: _draftStep.isValid
                                      ? _appendCurrentStepToMacro
                                      : null,
                                  style: FilledButton.styleFrom(
                                    backgroundColor:
                                        _kIosAmber.withValues(alpha: 0.26),
                                    foregroundColor: Colors.white,
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 10,
                                      vertical: 6,
                                    ),
                                    minimumSize: const Size(0, 32),
                                    shape: RoundedRectangleBorder(
                                      borderRadius: BorderRadius.circular(10),
                                    ),
                                  ),
                                  child: const Text(
                                    '+ 加入步骤',
                                    style: TextStyle(fontSize: 12),
                                  ),
                                ),
                              ],
                            ),
                          ],

                          const SizedBox(height: 14),
                          // Quick Preset Templates
                          const _SectionHeader('热门模板（一键填入）'),
                          const SizedBox(height: 6),
                          SizedBox(
                            height: 32,
                            child: ListView.separated(
                              scrollDirection: Axis.horizontal,
                              itemCount: CustomShortcut.presetTemplates().length,
                              separatorBuilder: (_, __) =>
                                  const SizedBox(width: 6),
                              itemBuilder: (context, idx) {
                                final p =
                                    CustomShortcut.presetTemplates()[idx];
                                return Material(
                                  color: _kIosGroupedBg,
                                  borderRadius: BorderRadius.circular(99),
                                  child: InkWell(
                                    borderRadius: BorderRadius.circular(99),
                                    onTap: () => _applyPreset(p),
                                    child: Container(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 11,
                                      ),
                                      alignment: Alignment.center,
                                      decoration: BoxDecoration(
                                        borderRadius:
                                            BorderRadius.circular(99),
                                        border: Border.all(
                                          color: _kIosSeparator,
                                        ),
                                      ),
                                      child: Text(
                                        '${p.label} · ${p.formula}',
                                        style: const TextStyle(
                                          color: Colors.white,
                                          fontSize: 11.5,
                                          fontWeight: FontWeight.w500,
                                        ),
                                      ),
                                    ),
                                  ),
                                );
                              },
                            ),
                          ),

                          const SizedBox(height: 14),
                          // Step 1: Modifiers
                          const _SectionHeader('1. 修饰键（可多选或全不选）'),
                          const SizedBox(height: 6),
                          Row(
                            children: ShortcutVkCatalog.modifiers.map((mod) {
                              final on = _selectedMods.contains(mod);
                              return Expanded(
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 3,
                                  ),
                                  child: _KeycapButton(
                                    label: mod,
                                    selected: on,
                                    height: 36,
                                    onTap: () => _toggleMod(mod),
                                  ),
                                ),
                              );
                            }).toList(),
                          ),

                          const SizedBox(height: 14),
                          // Step 2: Main Key Picker
                          const _SectionHeader('2. 主按键'),
                          const SizedBox(height: 6),
                          _IosSegmentedControl(
                            items: const ['字母', 'F1–F12', '导航', '数字符号'],
                            selectedIndex: _pickerTab,
                            onChanged: (idx) =>
                                setState(() => _pickerTab = idx),
                          ),
                          const SizedBox(height: 8),
                          _buildKeyGrid(),

                          const SizedBox(height: 14),
                          // Step 3: Inset Grouped Form (Label + Category)
                          const _SectionHeader('3. 名称与分组'),
                          const SizedBox(height: 6),
                          Container(
                            decoration: BoxDecoration(
                              color: _kIosGroupedBg,
                              borderRadius: BorderRadius.circular(14),
                              border: Border.all(color: _kIosSeparator),
                            ),
                            child: Column(
                              children: [
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 14,
                                    vertical: 4,
                                  ),
                                  child: Row(
                                    children: [
                                      const Text(
                                        '显示名称',
                                        style: TextStyle(
                                          color: Colors.white,
                                          fontSize: 13.5,
                                          fontWeight: FontWeight.w500,
                                        ),
                                      ),
                                      const SizedBox(width: 12),
                                      Expanded(
                                        child: TextField(
                                          controller: _labelCtrl,
                                          style: const TextStyle(
                                            color: Colors.white,
                                            fontSize: 14,
                                          ),
                                          textAlign: TextAlign.right,
                                          decoration: const InputDecoration(
                                            hintText: '可选，留空自动用键名',
                                            hintStyle: TextStyle(
                                              color: _kIosLabelSecondary,
                                              fontSize: 13,
                                            ),
                                            border: InputBorder.none,
                                            enabledBorder: InputBorder.none,
                                            focusedBorder: InputBorder.none,
                                            filled: false,
                                            isDense: true,
                                            contentPadding:
                                                EdgeInsets.symmetric(
                                              vertical: 10,
                                            ),
                                          ),
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                                const Divider(
                                  height: 1,
                                  indent: 14,
                                  color: _kIosSeparator,
                                ),
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 14,
                                    vertical: 10,
                                  ),
                                  child: Row(
                                    children: [
                                      const Text(
                                        '所属分组',
                                        style: TextStyle(
                                          color: Colors.white,
                                          fontSize: 13.5,
                                          fontWeight: FontWeight.w500,
                                        ),
                                      ),
                                      const Spacer(),
                                      Wrap(
                                        spacing: 6,
                                        children: CustomShortcut
                                            .editableCategories
                                            .map((cat) {
                                          final on = _category == cat;
                                          return GestureDetector(
                                            onTap: () {
                                              HapticFeedback.selectionClick();
                                              setState(() => _category = cat);
                                            },
                                            child: Container(
                                              padding:
                                                  const EdgeInsets.symmetric(
                                                horizontal: 10,
                                                vertical: 5,
                                              ),
                                              decoration: BoxDecoration(
                                                color: on
                                                    ? _kIosPink
                                                    : Colors.white.withValues(
                                                        alpha: 0.10,
                                                      ),
                                                borderRadius:
                                                    BorderRadius.circular(8),
                                              ),
                                              child: Text(
                                                cat,
                                                style: TextStyle(
                                                  color: on
                                                      ? Colors.white
                                                      : _kIosLabelSecondary,
                                                  fontSize: 12,
                                                  fontWeight: FontWeight.w600,
                                                ),
                                              ),
                                            ),
                                          );
                                        }).toList(),
                                      ),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildKeyGrid() {
    final List<String> keys;
    switch (_pickerTab) {
      case 0:
        keys = ShortcutVkCatalog.alphaKeys;
        break;
      case 1:
        keys = ShortcutVkCatalog.functionKeys;
        break;
      case 2:
        keys = ShortcutVkCatalog.navKeys;
        break;
      default:
        keys = ShortcutVkCatalog.numSymKeys;
        break;
    }

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        color: _kIosGroupedBg,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: _kIosSeparator),
      ),
      child: Wrap(
        spacing: 6,
        runSpacing: 6,
        children: keys.map((k) {
          final isWide = k.length >= 3;
          return SizedBox(
            width: isWide ? 58 : 40,
            child: _KeycapButton(
              label: k,
              selected: _selectedKey == k,
              height: 34,
              onTap: () => _selectKey(k),
            ),
          );
        }).toList(),
      ),
    );
  }
}

class _ShortcutManagerSheet extends StatelessWidget {
  final RcController controller;

  const _ShortcutManagerSheet({required this.controller});

  void _confirmReset(BuildContext context) {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('恢复默认快捷键'),
        content: const Text('确定清空当前自定义配置并恢复为系统默认快捷键？'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () {
              controller.resetShortcutsToDefaults();
              Navigator.pop(ctx);
            },
            child: const Text('恢复默认'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final mq = MediaQuery.of(context);
    final isLandscape = mq.size.width > mq.size.height;
    final maxHeight = mq.size.height * (isLandscape ? 0.92 : 0.82);
    final maxWidth = isLandscape ? 580.0 : mq.size.width;

    return Align(
      alignment: Alignment.bottomCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: maxHeight, maxWidth: maxWidth),
        child: Container(
          decoration: BoxDecoration(
            color: _kIosSheetBg,
            borderRadius: isLandscape
                ? BorderRadius.circular(26)
                : const BorderRadius.vertical(top: Radius.circular(28)),
            border: Border.all(color: _kIosSeparator, width: 0.8),
          ),
          margin: isLandscape
              ? const EdgeInsets.only(bottom: 10)
              : EdgeInsets.zero,
          child: SafeArea(
            top: false,
            child: AnimatedBuilder(
              animation: controller,
              builder: (context, _) {
                final items = controller.shortcuts;
                return Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Container(
                      width: 38,
                      height: 4.5,
                      margin: const EdgeInsets.only(top: 8, bottom: 6),
                      decoration: BoxDecoration(
                        color: Colors.white.withValues(alpha: 0.28),
                        borderRadius: BorderRadius.circular(99),
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      child: Row(
                        children: [
                          TextButton(
                            onPressed: () => _confirmReset(context),
                            style: TextButton.styleFrom(
                              foregroundColor: _kIosLabelSecondary,
                              padding: const EdgeInsets.symmetric(horizontal: 6),
                            ),
                            child: const Text('恢复默认', style: TextStyle(fontSize: 13.5)),
                          ),
                          const Expanded(
                            child: Text(
                              '管理快捷键',
                              textAlign: TextAlign.center,
                              style: TextStyle(
                                color: Colors.white,
                                fontSize: 16,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                          TextButton(
                            onPressed: () => Navigator.of(context).pop(),
                            style: TextButton.styleFrom(
                              foregroundColor: _kIosPink,
                              padding: const EdgeInsets.symmetric(horizontal: 6),
                            ),
                            child: const Text(
                              '完成',
                              style: TextStyle(
                                fontSize: 15,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    const Padding(
                      padding: EdgeInsets.fromLTRB(16, 0, 16, 8),
                      child: Text(
                        '拖动右侧把手可调整显示顺序，点铅笔编辑或删除不需要的快捷键',
                        style: TextStyle(
                          color: _kIosLabelSecondary,
                          fontSize: 11.5,
                        ),
                      ),
                    ),
                    const Divider(height: 1, color: _kIosSeparator),
                    Flexible(
                      child: ReorderableListView.builder(
                        shrinkWrap: true,
                        buildDefaultDragHandles: false,
                        padding: const EdgeInsets.fromLTRB(14, 10, 14, 8),
                        itemCount: items.length,
                        onReorder: (oldIndex, newIndex) {
                          HapticFeedback.selectionClick();
                          controller.reorderShortcut(oldIndex, newIndex);
                        },
                        proxyDecorator: (child, index, animation) {
                          return Material(
                            color: Colors.transparent,
                            elevation: 6,
                            child: child,
                          );
                        },
                        itemBuilder: (context, idx) {
                          final sc = items[idx];
                          final badgeColor = sc.danger
                              ? _kIosDanger
                              : sc.isMacro
                                  ? _kIosAmber
                                  : sc.custom
                                      ? _kIosPink
                                      : Colors.white54;
                          return Container(
                            key: ValueKey(sc.id),
                            margin: const EdgeInsets.only(bottom: 7),
                            padding: const EdgeInsets.symmetric(
                              horizontal: 12,
                              vertical: 8,
                            ),
                            decoration: BoxDecoration(
                              color: _kIosGroupedBg,
                              borderRadius: BorderRadius.circular(13),
                              border: Border.all(color: _kIosSeparator),
                            ),
                            child: Row(
                              children: [
                                Container(
                                  width: 4,
                                  height: 28,
                                  decoration: BoxDecoration(
                                    color: badgeColor,
                                    borderRadius: BorderRadius.circular(4),
                                  ),
                                ),
                                const SizedBox(width: 10),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Row(
                                        children: [
                                          Flexible(
                                            child: Text(
                                              sc.displayTitle,
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                              style: const TextStyle(
                                                color: Colors.white,
                                                fontSize: 14,
                                                fontWeight: FontWeight.w600,
                                              ),
                                            ),
                                          ),
                                          const SizedBox(width: 6),
                                          Container(
                                            padding: const EdgeInsets.symmetric(
                                              horizontal: 6,
                                              vertical: 1.5,
                                            ),
                                            decoration: BoxDecoration(
                                              color: Colors.white
                                                  .withValues(alpha: 0.10),
                                              borderRadius:
                                                  BorderRadius.circular(5),
                                            ),
                                            child: Text(
                                              sc.isMacro
                                                  ? '${sc.category} · 宏'
                                                  : sc.category,
                                              style: const TextStyle(
                                                color: _kIosLabelSecondary,
                                                fontSize: 10,
                                              ),
                                            ),
                                          ),
                                        ],
                                      ),
                                      const SizedBox(height: 2),
                                      Text(
                                        sc.formula,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: const TextStyle(
                                          color: _kIosLabelSecondary,
                                          fontSize: 11.5,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                                if (sc.special == null)
                                  IconButton(
                                    icon: const Icon(
                                      Icons.edit_outlined,
                                      size: 18,
                                      color: Colors.white70,
                                    ),
                                    tooltip: '编辑',
                                    constraints: const BoxConstraints(
                                      minWidth: 34,
                                      minHeight: 34,
                                    ),
                                    padding: EdgeInsets.zero,
                                    onPressed: () {
                                      showCustomShortcutBuilderSheet(
                                        context,
                                        controller: controller,
                                        editing: sc,
                                      );
                                    },
                                  ),
                                IconButton(
                                  icon: const Icon(
                                    Icons.delete_outline,
                                    size: 18,
                                    color: _kIosDanger,
                                  ),
                                  tooltip: '删除',
                                  constraints: const BoxConstraints(
                                    minWidth: 34,
                                    minHeight: 34,
                                  ),
                                  padding: EdgeInsets.zero,
                                  onPressed: () {
                                    HapticFeedback.lightImpact();
                                    controller.deleteShortcut(sc.id);
                                  },
                                ),
                                ReorderableDragStartListener(
                                  index: idx,
                                  child: const Padding(
                                    padding: EdgeInsets.only(left: 4),
                                    child: Icon(
                                      Icons.drag_handle_rounded,
                                      size: 20,
                                      color: Colors.white38,
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          );
                        },
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(14, 6, 14, 14),
                      child: SizedBox(
                        width: double.infinity,
                        height: 44,
                        child: FilledButton.icon(
                          onPressed: () {
                            showCustomShortcutBuilderSheet(
                              context,
                              controller: controller,
                            );
                          },
                          style: FilledButton.styleFrom(
                            backgroundColor: _kIosPink,
                            foregroundColor: Colors.white,
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(13),
                            ),
                          ),
                          icon: const Icon(Icons.add, size: 19),
                          label: const Text(
                            '新建自定义快捷键',
                            style: TextStyle(
                              fontSize: 14.5,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _IosSegmentedControl extends StatelessWidget {
  final List<String> items;
  final int selectedIndex;
  final ValueChanged<int> onChanged;

  const _IosSegmentedControl({
    required this.items,
    required this.selectedIndex,
    required this.onChanged,
  });

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(2.5),
      decoration: BoxDecoration(
        color: _kIosSegBg,
        borderRadius: BorderRadius.circular(10),
      ),
      child: Row(
        children: List.generate(items.length, (i) {
          final active = i == selectedIndex;
          return Expanded(
            child: GestureDetector(
              onTap: () => onChanged(i),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 160),
                padding: const EdgeInsets.symmetric(vertical: 6.5),
                decoration: BoxDecoration(
                  color: active ? _kIosSegActive : Colors.transparent,
                  borderRadius: BorderRadius.circular(7.5),
                  boxShadow: active
                      ? [
                          BoxShadow(
                            color: Colors.black.withValues(alpha: 0.28),
                            blurRadius: 4,
                            offset: const Offset(0, 1),
                          ),
                        ]
                      : null,
                ),
                child: Text(
                  items[i],
                  textAlign: TextAlign.center,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: active ? Colors.white : _kIosLabelSecondary,
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ),
          );
        }),
      ),
    );
  }
}

class _KeycapButton extends StatelessWidget {
  final String label;
  final bool selected;
  final double height;
  final VoidCallback onTap;

  const _KeycapButton({
    required this.label,
    required this.selected,
    required this.height,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return Material(
      color: selected ? _kIosPink : Colors.white.withValues(alpha: 0.14),
      borderRadius: BorderRadius.circular(9),
      child: InkWell(
        borderRadius: BorderRadius.circular(9),
        onTap: onTap,
        child: Container(
          height: height,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(9),
            border: Border.all(
              color: selected
                  ? Colors.white.withValues(alpha: 0.35)
                  : Colors.white.withValues(alpha: 0.12),
              width: 0.6,
            ),
          ),
          child: Text(
            label,
            maxLines: 1,
            style: TextStyle(
              color: Colors.white,
              fontSize: label.length >= 3 ? 11.5 : 13,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ),
    );
  }
}

class _SectionHeader extends StatelessWidget {
  final String text;

  const _SectionHeader(this.text);

  @override
  Widget build(BuildContext context) {
    return Text(
      text,
      style: const TextStyle(
        color: _kIosLabelSecondary,
        fontSize: 11.5,
        fontWeight: FontWeight.w600,
      ),
    );
  }
}
