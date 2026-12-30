import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import '../controllers/rc_controller.dart';
import '../models/app_state.dart';
import '../models/custom_shortcut.dart';
import '../theme/app_theme.dart';
import '../widgets/custom_shortcut_sheets.dart';

enum _TouchControlMode { trackpad, direct }

const String _kImeSentinel = '\u200B';

class RemoteViewerScreen extends StatefulWidget {
  final RcController controller;

  const RemoteViewerScreen({super.key, required this.controller});

  @override
  State<RemoteViewerScreen> createState() => _RemoteViewerScreenState();
}

class _RemoteViewerScreenState extends State<RemoteViewerScreen> {
  _TouchControlMode _mode = _TouchControlMode.trackpad;
  bool _landscapeLocked = false;
  bool _hudVisible = true;
  bool _shortcutBarOpen = false;
  String _activeShortcutCategory = '全部';
  String? _shortcutFeedbackText;
  Timer? _shortcutFeedbackTimer;
  bool _dragLockActive = false;
  bool _dockMoreOpen = false;
  bool _mouseWheelOpen = false;
  double? _mouseDockBottom;
  double? _wheelRightOffset;
  double? _wheelBottomOffset;
  bool _rotaryDragging = false;
  bool _rotaryHasRotated = false;
  double _rotaryLastAngle = 0.0;
  double _rotaryAngleAccum = 0.0;
  double _rotaryKnobAngle = -math.pi / 2;
  int _rotarySpinDir = 0; // 1 = counter-clockwise (up), -1 = clockwise (down), 0 = idle

  // Invisible system-keyboard bridge (no floating bar; directly opens phone's default IME)
  bool _inputBarOpen = false;
  bool _inputHadFocus = false;
  bool _submittingInput = false;
  bool _imeResetting = false;
  final TextEditingController _inputCtrl = TextEditingController(
    text: _kImeSentinel,
  );
  final FocusNode _inputFocus = FocusNode();

  // Target max FPS (applies to both P2P and Relay modes)
  int _selectedMaxFps = 60;

  // Sticky modifier key states
  bool _modCtrl = false;
  bool _modAlt = false;
  bool _modShift = false;
  bool _modWin = false;

  // Virtual cursor normalized coordinates [0, 1]
  double _cursorX = 0.5;
  double _cursorY = 0.5;

  // Canvas zoom & pan state (screen-space transform around fitted video rect)
  double _zoom = 1.0;
  Offset _pan = Offset.zero;

  // Gesture tracking state
  double _gestureStartZoom = 1.0;
  Offset _gestureStartFocal = Offset.zero;
  Offset _gestureStartPan = Offset.zero;
  Offset _lastFocal = Offset.zero;
  int _maxPointersInGesture = 0;
  bool _directDragDown = false;
  bool _gestureMoved = false;
  double _wheelAccum = 0.0;
  int _lastMoveSentMs = 0;

  @override
  void initState() {
    super.initState();
    WakelockPlus.enable();
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.immersiveSticky);
    _inputFocus.addListener(_onInputFocusChanged);
    _inputCtrl.addListener(_onSystemImeChanged);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      // #3 Cursor dedup: hide remote built-in red dot in trackpad mode (we draw crisp white arrow)
      widget.controller.setCursorOverlay(_mode == _TouchControlMode.direct);
    });
  }

  @override
  void dispose() {
    _shortcutFeedbackTimer?.cancel();
    _inputFocus.removeListener(_onInputFocusChanged);
    _inputCtrl.removeListener(_onSystemImeChanged);
    _inputCtrl.dispose();
    _inputFocus.dispose();
    _releaseAllHeldInputs();
    WakelockPlus.disable();
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
    SystemChrome.setPreferredOrientations(const [
      DeviceOrientation.portraitUp,
      DeviceOrientation.portraitDown,
      DeviceOrientation.landscapeLeft,
      DeviceOrientation.landscapeRight,
    ]);
    super.dispose();
  }

  void _releaseAllHeldInputs() {
    if (_dragLockActive || _directDragDown) {
      widget.controller.sendPointerButton(
        _cursorX,
        _cursorY,
        button: 0,
        pressed: false,
      );
      _dragLockActive = false;
      _directDragDown = false;
    }
    if (_modCtrl) widget.controller.sendKeyAction(WinVk.control, false);
    if (_modAlt) widget.controller.sendKeyAction(WinVk.alt, false);
    if (_modShift) widget.controller.sendKeyAction(WinVk.shift, false);
    if (_modWin) widget.controller.sendKeyAction(WinVk.lWin, false);
    _modCtrl = false;
    _modAlt = false;
    _modShift = false;
    _modWin = false;
  }

  void _toggleOrientation() {
    setState(() => _landscapeLocked = !_landscapeLocked);
    if (_landscapeLocked) {
      SystemChrome.setPreferredOrientations(const [
        DeviceOrientation.landscapeLeft,
        DeviceOrientation.landscapeRight,
      ]);
    } else {
      SystemChrome.setPreferredOrientations(const [
        DeviceOrientation.portraitUp,
        DeviceOrientation.portraitDown,
        DeviceOrientation.landscapeLeft,
        DeviceOrientation.landscapeRight,
      ]);
    }
  }

  void _resetZoom() {
    setState(() {
      _zoom = 1.0;
      _pan = Offset.zero;
    });
  }

  void _toggleDragLock() {
    final next = !_dragLockActive;
    setState(() => _dragLockActive = next);
    widget.controller.sendPointerButton(
      _cursorX,
      _cursorY,
      button: 0,
      pressed: next,
    );
  }

  void _resetRotaryWheelState() {
    if (_rotaryDragging || _rotarySpinDir != 0) {
      setState(() {
        _rotaryDragging = false;
        _rotaryHasRotated = false;
        _rotaryAngleAccum = 0.0;
        _rotarySpinDir = 0;
      });
    } else {
      _rotaryDragging = false;
      _rotaryHasRotated = false;
      _rotaryAngleAccum = 0.0;
      _rotarySpinDir = 0;
    }
  }

  void _onRotaryPointerDown(PointerDownEvent event, double dialSize) {
    final center = dialSize * 0.5;
    final dx = event.localPosition.dx - center;
    final dy = event.localPosition.dy - center;
    final dist = math.sqrt(dx * dx + dy * dy);
    // Ignore touches inside the center middle-click button
    if (dist < 28.0) return;
    final angle = math.atan2(dy, dx);
    setState(() {
      _rotaryDragging = true;
      _rotaryHasRotated = false;
      _rotaryLastAngle = angle;
      _rotaryKnobAngle = angle;
      _rotaryAngleAccum = 0.0;
      _rotarySpinDir = 0;
    });
  }

  void _onRotaryPointerMove(PointerMoveEvent event, double dialSize) {
    if (!_rotaryDragging) return;
    final center = dialSize * 0.5;
    final dx = event.localPosition.dx - center;
    final dy = event.localPosition.dy - center;
    final dist = math.sqrt(dx * dx + dy * dy);
    if (dist < 14.0) return;

    final curAngle = math.atan2(dy, dx);
    var delta = curAngle - _rotaryLastAngle;
    while (delta > math.pi) {
      delta -= 2 * math.pi;
    }
    while (delta < -math.pi) {
      delta += 2 * math.pi;
    }
    _rotaryLastAngle = curAngle;
    _rotaryKnobAngle = curAngle;
    _rotaryAngleAccum += delta;
    if (delta.abs() > 0.025) {
      _rotaryHasRotated = true;
    }

    // ~24 deg per scroll tick (15 notches per full revolution)
    // Clockwise (delta > 0) => scroll down (-120); Counter-clockwise (delta < 0) => scroll up (+120)
    const stepRad = 0.42;
    var spinDir = _rotarySpinDir;
    while (_rotaryAngleAccum >= stepRad) {
      widget.controller.sendPointerWheel(-120);
      HapticFeedback.selectionClick();
      _rotaryAngleAccum -= stepRad;
      spinDir = -1;
      _rotaryHasRotated = true;
    }
    while (_rotaryAngleAccum <= -stepRad) {
      widget.controller.sendPointerWheel(120);
      HapticFeedback.selectionClick();
      _rotaryAngleAccum += stepRad;
      spinDir = 1;
      _rotaryHasRotated = true;
    }
    setState(() {
      _rotarySpinDir = spinDir;
    });
  }

  void _onRotaryPointerUp(PointerUpEvent event, double dialSize) {
    if (_rotaryDragging && !_rotaryHasRotated) {
      // Quick tap on top/bottom half of the ring for single-notch micro-scroll
      final dy = event.localPosition.dy - dialSize * 0.5;
      if (dy < -12.0) {
        HapticFeedback.lightImpact();
        widget.controller.sendPointerWheel(120);
      } else if (dy > 12.0) {
        HapticFeedback.lightImpact();
        widget.controller.sendPointerWheel(-120);
      }
    }
    _resetRotaryWheelState();
  }

  double _resolveMouseDockBottom(
    Size viewport,
    double safeTop,
    double safeBottom,
  ) {
    final minBottom = _hudVisible
        ? (safeBottom + (_shortcutBarOpen ? 216.0 : 76.0))
        : (safeBottom + 20.0);
    final maxBottom = math.max(
      minBottom,
      viewport.height - safeTop - (_hudVisible ? 96.0 : 64.0),
    );
    final desired = _mouseDockBottom ?? (minBottom + 10.0);
    return desired.clamp(minBottom, maxBottom);
  }

  void _showShortcutFeedback(String text) {
    _shortcutFeedbackTimer?.cancel();
    setState(() => _shortcutFeedbackText = text);
    _shortcutFeedbackTimer = Timer(const Duration(milliseconds: 1350), () {
      if (mounted) {
        setState(() => _shortcutFeedbackText = null);
      }
    });
  }

  Future<void> _triggerCustomShortcut(CustomShortcut sc) async {
    HapticFeedback.selectionClick();
    final prefix = sc.isMacro ? '宏 · ' : '';
    final detail = sc.showFormulaSubtitle
        ? '${sc.displayTitle} (${sc.formula})'
        : sc.displayTitle;
    _showShortcutFeedback('$prefix$detail');
    await widget.controller.triggerShortcut(sc);
  }

  void _toggleModifier(String name) {
    setState(() {
      switch (name) {
        case 'ctrl':
          _modCtrl = !_modCtrl;
          widget.controller.sendKeyAction(WinVk.control, _modCtrl);
          break;
        case 'alt':
          _modAlt = !_modAlt;
          widget.controller.sendKeyAction(WinVk.alt, _modAlt);
          break;
        case 'shift':
          _modShift = !_modShift;
          widget.controller.sendKeyAction(WinVk.shift, _modShift);
          break;
        case 'win':
          _modWin = !_modWin;
          widget.controller.sendKeyAction(WinVk.lWin, _modWin);
          break;
      }
    });
  }

  void _sendKeyWithActiveModifiers(int vkCode) {
    widget.controller.sendKeyTap(vkCode);
    // Auto-release sticky modifiers after dispatching one key tap so users do not get stuck
    if (_modCtrl || _modAlt || _modShift || _modWin) {
      setState(() {
        if (_modCtrl) {
          widget.controller.sendKeyAction(WinVk.control, false);
          _modCtrl = false;
        }
        if (_modAlt) {
          widget.controller.sendKeyAction(WinVk.alt, false);
          _modAlt = false;
        }
        if (_modShift) {
          widget.controller.sendKeyAction(WinVk.shift, false);
          _modShift = false;
        }
        if (_modWin) {
          widget.controller.sendKeyAction(WinVk.lWin, false);
          _modWin = false;
        }
      });
    }
  }

  Rect _computeFittedRect(Size viewport, double remoteW, double remoteH) {
    final safeW = remoteW <= 0 ? 16.0 : remoteW;
    final safeH = remoteH <= 0 ? 9.0 : remoteH;
    final scale = math.min(viewport.width / safeW, viewport.height / safeH);
    final w = safeW * scale;
    final h = safeH * scale;
    return Rect.fromLTWH(
      (viewport.width - w) * 0.5,
      (viewport.height - h) * 0.5,
      w,
      h,
    );
  }

  Rect _computeTransformedRect(Size viewport, double remoteW, double remoteH) {
    final base = _computeFittedRect(viewport, remoteW, remoteH);
    final scaledW = base.width * _zoom;
    final scaledH = base.height * _zoom;
    final cx = viewport.width * 0.5 + _pan.dx;
    final cy = viewport.height * 0.5 + _pan.dy;
    return Rect.fromCenter(
      center: Offset(cx, cy),
      width: scaledW,
      height: scaledH,
    );
  }

  Offset _clampPan(Offset rawPan, Size viewport, double remoteW, double remoteH,
      double zoom) {
    if (zoom <= 1.01) return Offset.zero;
    final base = _computeFittedRect(viewport, remoteW, remoteH);
    final maxDx = math.max(0.0, (base.width * zoom - viewport.width) * 0.5 + 48);
    final maxDy =
        math.max(0.0, (base.height * zoom - viewport.height) * 0.5 + 48);
    return Offset(
      rawPan.dx.clamp(-maxDx, maxDx),
      rawPan.dy.clamp(-maxDy, maxDy),
    );
  }

  Offset _screenToNorm(Offset localPos, Rect videoRect) {
    if (videoRect.width <= 1 || videoRect.height <= 1) {
      return const Offset(0.5, 0.5);
    }
    final nx = ((localPos.dx - videoRect.left) / videoRect.width).clamp(0.0, 1.0);
    final ny = ((localPos.dy - videoRect.top) / videoRect.height).clamp(0.0, 1.0);
    return Offset(nx, ny);
  }

  void _throttledPointerMove(double nx, double ny, {bool force = false}) {
    final now = DateTime.now().millisecondsSinceEpoch;
    if (force || now - _lastMoveSentMs >= 14) {
      _lastMoveSentMs = now;
      widget.controller.sendPointerMove(nx, ny);
    }
  }

  void _resetImeSentinel() {
    _imeResetting = true;
    _inputCtrl.value = const TextEditingValue(
      text: _kImeSentinel,
      selection: TextSelection.collapsed(offset: 1),
    );
    _imeResetting = false;
  }

  void _onSystemImeChanged() {
    if (_imeResetting || !_inputBarOpen) return;
    final val = _inputCtrl.value;
    // Wait for CJK IME composing (e.g. pinyin candidate selection) to commit
    if (val.composing.isValid && !val.composing.isCollapsed) {
      return;
    }
    final raw = val.text;
    if (raw.isEmpty) {
      widget.controller.sendKeyTap(WinVk.backspace);
      _resetImeSentinel();
      return;
    }
    final committed = raw.replaceAll(_kImeSentinel, '');
    if (committed.isNotEmpty) {
      widget.controller.sendTextInput(committed);
      _resetImeSentinel();
    } else if (val.selection.baseOffset != 1) {
      _resetImeSentinel();
    }
  }

  void _onInputFocusChanged() {
    if (_inputFocus.hasFocus) {
      _inputHadFocus = true;
    } else if (_inputBarOpen && _inputHadFocus && !_submittingInput) {
      setState(() {
        _inputBarOpen = false;
        _inputHadFocus = false;
      });
    }
  }

  void _openInputBar() {
    setState(() {
      _inputBarOpen = true;
      _inputHadFocus = false;
      _mouseWheelOpen = false;
    });
    _resetImeSentinel();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _inputFocus.requestFocus();
      }
    });
  }

  void _closeInputBar() {
    _inputHadFocus = false;
    _inputFocus.unfocus();
    if (_inputBarOpen) {
      setState(() => _inputBarOpen = false);
    }
  }

  void _submitInputText() {
    _submittingInput = true;
    final pending = _inputCtrl.text.replaceAll(_kImeSentinel, '');
    if (pending.isNotEmpty) {
      widget.controller.sendTextInput(pending);
    }
    widget.controller.sendKeyTap(WinVk.enter);
    _resetImeSentinel();
    _inputFocus.requestFocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _submittingInput = false;
      if (mounted && _inputBarOpen && !_inputFocus.hasFocus) {
        _inputFocus.requestFocus();
      }
    });
  }

  void _cycleMonitor(ViewerSessionModel viewer) {
    if (viewer.monitors.length <= 1) return;
    final int nextIdx;
    if (viewer.activeMonitor < 0) {
      nextIdx = 0;
    } else if (viewer.activeMonitor + 1 < viewer.monitors.length) {
      nextIdx = viewer.activeMonitor + 1;
    } else {
      nextIdx = -1; // Combined virtual screen
    }
    widget.controller.setMonitor(nextIdx);
  }

  String _monitorShortLabel(ViewerSessionModel viewer) {
    if (viewer.activeMonitor < 0) {
      return '全屏(${viewer.monitors.length})';
    }
    return '屏${viewer.activeMonitor + 1}';
  }

  String _formatBitrate(int kbps) {
    if (kbps >= 1000) {
      return '${(kbps / 1000.0).toStringAsFixed(1)}Mbps';
    }
    return '${kbps}kbps';
  }

  void _showFileTransferSheet() {
    _closeInputBar();
    final curPath = widget.controller.state.viewer?.remotePath ?? '';
    widget.controller.fileListRemote(curPath);
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: const Color(0xFF171A22),
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(18)),
      ),
      builder: (_) => _MobileFileTransferSheet(controller: widget.controller),
    );
  }

  void _showQualitySheet(MobileAppState st) {
    final viewer = st.viewer;
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  const Text(
                    '画质与传输设置',
                    style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
                  ),
                  const Spacer(),
                  if (viewer != null)
                    Text(
                      '${viewer.captureBackend} · ${viewer.codecName} · ${_formatBitrate(viewer.bitrateKbps)}',
                      style: const TextStyle(fontSize: 11, color: Colors.grey),
                    ),
                ],
              ),
              if (viewer != null && viewer.p2pDiag.isNotEmpty) ...[
                const SizedBox(height: 8),
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
                  decoration: BoxDecoration(
                    color: (viewer.linkMode == 'p2p'
                            ? Colors.green
                            : Colors.orange)
                        .withValues(alpha: 0.12),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Text(
                    '打洞诊断：${viewer.p2pDiag}',
                    style: TextStyle(
                      fontSize: 11,
                      color: viewer.linkMode == 'p2p'
                          ? Colors.green.shade700
                          : Colors.orange.shade800,
                    ),
                  ),
                ),
              ],
              const SizedBox(height: 12),
              const Text('画面分辨率 / 压缩质量', style: TextStyle(fontSize: 13)),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: QualityOption.all.map((opt) {
                  final selected = st.qualityPreset == opt.index;
                  return ChoiceChip(
                    label: Text(opt.label),
                    selected: selected,
                    onSelected: (_) {
                      widget.controller.setQuality(opt.index);
                      Navigator.pop(ctx);
                    },
                  );
                }).toList(),
              ),
              const SizedBox(height: 16),
              const Text('目标帧率上限（P2P / 中继均生效）', style: TextStyle(fontSize: 13)),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [15, 30, 45, 60, 90, 120].map((fps) {
                  return ChoiceChip(
                    label: Text('$fps FPS'),
                    selected: _selectedMaxFps == fps,
                    onSelected: (_) {
                      setState(() => _selectedMaxFps = fps);
                      widget.controller.setFrameRate(fps);
                      Navigator.pop(ctx);
                    },
                  );
                }).toList(),
              ),
            ],
          ),
        ),
      ),
    );
  }

  void _confirmDisconnect() {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('断开远程控制'),
        content: const Text('确定结束当前远程控制会话并返回主界面？'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () {
              Navigator.pop(ctx);
              _releaseAllHeldInputs();
              widget.controller.disconnect();
            },
            child: const Text('断开'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final st = widget.controller.state;
    final viewer = st.viewer;
    final img = widget.controller.currentImage;

    if (viewer == null) {
      return const Scaffold(
        backgroundColor: Colors.black,
        body: Center(child: CircularProgressIndicator()),
      );
    }

    final remoteW = (img?.width ?? viewer.remoteWidth).toDouble();
    final remoteH = (img?.height ?? viewer.remoteHeight).toDouble();

    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) {
          _confirmDisconnect();
        }
      },
      child: Scaffold(
        backgroundColor: Colors.black,
        resizeToAvoidBottomInset: false,
        body: LayoutBuilder(
          builder: (context, constraints) {
            final viewport = Size(constraints.maxWidth, constraints.maxHeight);
            final videoRect = _computeTransformedRect(viewport, remoteW, remoteH);
            final isLandscapeViewport = viewport.width > viewport.height;

            return Stack(
              children: [
                // 1. Fullscreen Interactive Remote Desktop Canvas
                Positioned.fill(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTapUp: (details) {
                      // #1 Tap blank canvas auto-collapses rotary wheel cleanly
                      if (_mouseWheelOpen) {
                        _resetRotaryWheelState();
                        setState(() => _mouseWheelOpen = false);
                      }
                      if (_dragLockActive) return;
                      if (_mode == _TouchControlMode.direct) {
                        final norm =
                            _screenToNorm(details.localPosition, videoRect);
                        setState(() {
                          _cursorX = norm.dx;
                          _cursorY = norm.dy;
                        });
                        widget.controller.sendClick(_cursorX, _cursorY, button: 0);
                      } else {
                        widget.controller.sendClick(_cursorX, _cursorY, button: 0);
                      }
                    },
                    onDoubleTapDown: (details) {
                      if (_dragLockActive) return;
                      if (_mode == _TouchControlMode.direct) {
                        final norm =
                            _screenToNorm(details.localPosition, videoRect);
                        setState(() {
                          _cursorX = norm.dx;
                          _cursorY = norm.dy;
                        });
                      }
                    },
                    onDoubleTap: () {
                      if (_dragLockActive) return;
                      widget.controller.sendDoubleClick(_cursorX, _cursorY);
                    },
                    onLongPressStart: (details) {
                      if (_dragLockActive) return;
                      if (_mode == _TouchControlMode.direct) {
                        final norm =
                            _screenToNorm(details.localPosition, videoRect);
                        setState(() {
                          _cursorX = norm.dx;
                          _cursorY = norm.dy;
                        });
                      }
                      HapticFeedback.mediumImpact();
                      widget.controller.sendClick(_cursorX, _cursorY, button: 1);
                    },
                    onScaleStart: (details) {
                      _gestureStartZoom = _zoom;
                      _gestureStartFocal = details.localFocalPoint;
                      _gestureStartPan = _pan;
                      _lastFocal = details.localFocalPoint;
                      if (_dockMoreOpen) {
                        setState(() => _dockMoreOpen = false);
                      }
                      _maxPointersInGesture = details.pointerCount;
                      _gestureMoved = false;
                      _wheelAccum = 0.0;
                      _directDragDown = false;
                    },
                    onScaleUpdate: (details) {
                      if (details.pointerCount > _maxPointersInGesture) {
                        if (_dockMoreOpen) {
                        setState(() => _dockMoreOpen = false);
                      }
                      _maxPointersInGesture = details.pointerCount;
                      }
                      final delta = details.localFocalPoint - _lastFocal;
                      _lastFocal = details.localFocalPoint;
                      final totalDist =
                          (details.localFocalPoint - _gestureStartFocal).distance;
                      if (totalDist > 6.0 ||
                          (details.pointerCount >= 2 &&
                              (details.scale - 1.0).abs() > 0.04)) {
                        _gestureMoved = true;
                      }

                      // Multi-finger gesture: pinch-zoom & pan, or 2-finger scroll in trackpad mode
                      if (details.pointerCount >= 2) {
                        if (_directDragDown) {
                          widget.controller.sendPointerButton(
                            _cursorX,
                            _cursorY,
                            button: 0,
                            pressed: false,
                          );
                          _directDragDown = false;
                        }
                        final scaleChanged = (details.scale - 1.0).abs() > 0.04;
                        if (!scaleChanged &&
                            _zoom <= 1.02 &&
                            _mode == _TouchControlMode.trackpad &&
                            delta.dy.abs() > delta.dx.abs() * 1.15) {
                          // Two-finger vertical scroll -> remote mouse wheel
                          _wheelAccum += delta.dy;
                          const stepPx = 18.0;
                          while (_wheelAccum.abs() >= stepPx) {
                            final step = _wheelAccum > 0 ? 120 : -120;
                            widget.controller.sendPointerWheel(step);
                            _wheelAccum -= (_wheelAccum > 0 ? stepPx : -stepPx);
                          }
                        } else {
                          // #3 Focal-point pinch zoom: keeps the point under the user's fingers anchored
                          final nextZoom =
                              (_gestureStartZoom * details.scale).clamp(1.0, 4.5);
                          final vpCenter =
                              Offset(viewport.width * 0.5, viewport.height * 0.5);
                          final startFocalRel = _gestureStartFocal - vpCenter;
                          final curFocalRel = details.localFocalPoint - vpCenter;
                          final scaleRatio = nextZoom / _gestureStartZoom;
                          final rawPan =
                              (_gestureStartPan - startFocalRel) * scaleRatio +
                                  curFocalRel;
                          setState(() {
                            _zoom = nextZoom;
                            _pan = _clampPan(
                              rawPan,
                              viewport,
                              remoteW,
                              remoteH,
                              nextZoom,
                            );
                          });
                        }
                        return;
                      }

                      // Single-finger gesture
                      if (_maxPointersInGesture >= 2) return;

                      if (_mode == _TouchControlMode.trackpad) {
                        // Relative trackpad cursor movement (smooth, high-precision)
                        final speed = 1.35 / _zoom;
                        final dxNorm = delta.dx * speed / math.max(videoRect.width, 320);
                        final dyNorm = delta.dy * speed / math.max(videoRect.height, 200);
                        final nextX = (_cursorX + dxNorm).clamp(0.0, 1.0);
                        final nextY = (_cursorY + dyNorm).clamp(0.0, 1.0);
                        setState(() {
                          _cursorX = nextX;
                          _cursorY = nextY;
                        });
                        _throttledPointerMove(nextX, nextY);
                      } else {
                        // Direct touch drag: pan if zoomed and drag-lock is off, else mouse drag
                        if (_zoom > 1.05 && !_dragLockActive) {
                          setState(() {
                            _pan = _clampPan(
                              _pan + delta,
                              viewport,
                              remoteW,
                              remoteH,
                              _zoom,
                            );
                          });
                        } else {
                          final norm =
                              _screenToNorm(details.localFocalPoint, videoRect);
                          setState(() {
                            _cursorX = norm.dx;
                            _cursorY = norm.dy;
                          });
                          if (_dragLockActive) {
                            _throttledPointerMove(norm.dx, norm.dy);
                          } else if (!_directDragDown && _gestureMoved) {
                            _directDragDown = true;
                            final startNorm =
                                _screenToNorm(_gestureStartFocal, videoRect);
                            widget.controller
                                .sendPointerMove(startNorm.dx, startNorm.dy);
                            widget.controller.sendPointerButton(
                              startNorm.dx,
                              startNorm.dy,
                              button: 0,
                              pressed: true,
                            );
                            _throttledPointerMove(norm.dx, norm.dy);
                          } else if (_directDragDown) {
                            _throttledPointerMove(norm.dx, norm.dy);
                          }
                        }
                      }
                    },
                    onScaleEnd: (_) {
                      // Two-finger quick tap -> right click
                      if (_maxPointersInGesture == 2 && !_gestureMoved) {
                        HapticFeedback.lightImpact();
                        widget.controller.sendClick(_cursorX, _cursorY, button: 1);
                      }
                      if (_directDragDown) {
                        widget.controller.sendPointerButton(
                          _cursorX,
                          _cursorY,
                          button: 0,
                          pressed: false,
                        );
                        _directDragDown = false;
                      }
                      _maxPointersInGesture = 0;
                    },
                    child: CustomPaint(
                      size: viewport,
                      painter: _RemoteFramePainter(
                        image: img,
                        videoRect: videoRect,
                        showVirtualCursor:
                            _mode == _TouchControlMode.trackpad || _dragLockActive,
                        cursorNorm: Offset(_cursorX, _cursorY),
                        dragLockActive: _dragLockActive,
                      ),
                    ),
                  ),
                ),

                // Waiting / Negotiating Overlay before first video frame arrives
                if (img == null)
                  Center(
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 20,
                        vertical: 16,
                      ),
                      decoration: BoxDecoration(
                        color: Colors.black.withValues(alpha: 0.75),
                        borderRadius: BorderRadius.circular(14),
                        border: Border.all(color: Colors.white24),
                      ),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const CircularProgressIndicator(color: Colors.white),
                          const SizedBox(height: 12),
                          Text(
                            viewer.statusText.isEmpty
                                ? '正在建立安全加密连接...'
                                : viewer.statusText,
                            style: const TextStyle(color: Colors.white),
                          ),
                          const SizedBox(height: 4),
                          Text(
                            '${viewer.peerName} (${viewer.peerIdFormatted})',
                            style: const TextStyle(
                              color: Colors.white70,
                              fontSize: 12,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),

                // 2. Top Status HUD Bar
                if (_hudVisible)
                  Positioned(
                    top: 0,
                    left: 0,
                    right: 0,
                    child: SafeArea(
                      bottom: false,
                      child: Container(
                        margin: const EdgeInsets.fromLTRB(10, 6, 10, 0),
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 6,
                        ),
                        decoration: BoxDecoration(
                          color: Colors.black.withValues(alpha: 0.68),
                          borderRadius: BorderRadius.circular(12),
                          border: Border.all(color: Colors.white12),
                        ),
                        child: Row(
                          children: [
                            _buildLinkBadge(viewer),
                            const SizedBox(width: 8),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Text(
                                    viewer.peerName,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      color: Colors.white,
                                      fontSize: 13,
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                  Text(
                                    '${viewer.rttMs}ms · ${viewer.fps}FPS · ${viewer.captureBackend} ${_formatBitrate(viewer.bitrateKbps)}',
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      color: Colors.white70,
                                      fontSize: 11,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            const SizedBox(width: 4),
                            if (viewer.monitors.length > 1) ...[
                              Material(
                                color: RcColors.accent.withValues(alpha: 0.78),
                                borderRadius: BorderRadius.circular(8),
                                child: InkWell(
                                  borderRadius: BorderRadius.circular(8),
                                  onTap: () => _cycleMonitor(viewer),
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 7,
                                      vertical: 4,
                                    ),
                                    child: Text(
                                      _monitorShortLabel(viewer),
                                      style: const TextStyle(
                                        color: Colors.white,
                                        fontSize: 11,
                                        fontWeight: FontWeight.w600,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                              const SizedBox(width: 4),
                            ],
                            Material(
                              color: Colors.white.withValues(alpha: 0.14),
                              borderRadius: BorderRadius.circular(8),
                              child: InkWell(
                                borderRadius: BorderRadius.circular(8),
                                onTap: () => _showQualitySheet(st),
                                child: Container(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 7,
                                    vertical: 4,
                                  ),
                                  decoration: BoxDecoration(
                                    borderRadius: BorderRadius.circular(8),
                                    border: Border.all(color: Colors.white24),
                                  ),
                                  child: Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      const Icon(
                                        Icons.hd_outlined,
                                        color: Colors.white,
                                        size: 14,
                                      ),
                                      const SizedBox(width: 3),
                                      Text(
                                        st.qualityLabel,
                                        style: const TextStyle(
                                          color: Colors.white,
                                          fontSize: 11,
                                          fontWeight: FontWeight.w600,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                            IconButton(
                              tooltip: '双向文件传输',
                              iconSize: 19,
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: 32,
                                minHeight: 32,
                              ),
                              color: Colors.white,
                              icon: const Icon(Icons.folder_outlined),
                              onPressed: _showFileTransferSheet,
                            ),
                            IconButton(
                              tooltip: viewer.audioEnabled ? '静音远端声音' : '开启远端声音',
                              iconSize: 19,
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: 32,
                                minHeight: 32,
                              ),
                              color: viewer.audioEnabled
                                  ? Colors.greenAccent
                                  : Colors.white70,
                              icon: Icon(
                                viewer.audioEnabled
                                    ? Icons.volume_up
                                    : Icons.volume_off_outlined,
                              ),
                              onPressed: () => widget.controller
                                  .setAudioEnabled(!viewer.audioEnabled),
                            ),
                            if (_inputBarOpen)
                              IconButton(
                                tooltip: '收起键盘',
                                iconSize: 19,
                                padding: EdgeInsets.zero,
                                constraints: const BoxConstraints(
                                  minWidth: 32,
                                  minHeight: 32,
                                ),
                                color: RcColors.accentLight,
                                icon: const Icon(Icons.keyboard_hide_outlined),
                                onPressed: _closeInputBar,
                              ),
                            if (_zoom > 1.05)
                              IconButton(
                                tooltip: '重置缩放',
                                iconSize: 19,
                                padding: EdgeInsets.zero,
                                constraints: const BoxConstraints(
                                  minWidth: 32,
                                  minHeight: 32,
                                ),
                                color: Colors.white,
                                icon: const Icon(Icons.fit_screen),
                                onPressed: _resetZoom,
                              ),
                            IconButton(
                              tooltip: _landscapeLocked ? '解除横屏锁定' : '切换横屏',
                              iconSize: 19,
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: 32,
                                minHeight: 32,
                              ),
                              color: Colors.white,
                              icon: Icon(_landscapeLocked
                                  ? Icons.screen_rotation_alt
                                  : Icons.screen_lock_landscape),
                              onPressed: _toggleOrientation,
                            ),
                            IconButton(
                              tooltip: '隐藏工具栏',
                              iconSize: 19,
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: 32,
                                minHeight: 32,
                              ),
                              color: Colors.white70,
                              icon: const Icon(Icons.visibility_off_outlined),
                              onPressed: () =>
                                  setState(() => _hudVisible = false),
                            ),
                            IconButton(
                              tooltip: '断开远控',
                              iconSize: 19,
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: 32,
                                minHeight: 32,
                              ),
                              color: Colors.redAccent,
                              icon: const Icon(Icons.close),
                              onPressed: _confirmDisconnect,
                            ),
                          ],
                        ),
                      ),
                    ),
                  )
                else
                  // Sleek bottom-right iOS liquid-glass orb to restore HUD
                  Positioned(
                    right: 14,
                    bottom: 16,
                    child: SafeArea(
                      top: false,
                      child: Container(
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          boxShadow: [
                            BoxShadow(
                              color: Colors.black.withValues(alpha: 0.48),
                              blurRadius: 24,
                              offset: const Offset(0, 8),
                            ),
                          ],
                        ),
                        child: ClipOval(
                          child: BackdropFilter(
                            filter: ui.ImageFilter.blur(sigmaX: 24, sigmaY: 24),
                            child: Material(
                              color: const Color(0xB81C1C22),
                              shape: const CircleBorder(),
                              child: InkWell(
                                customBorder: const CircleBorder(),
                                onTap: () {
                                  HapticFeedback.selectionClick();
                                  setState(() => _hudVisible = true);
                                },
                                child: Container(
                                  width: 48,
                                  height: 48,
                                  decoration: BoxDecoration(
                                    shape: BoxShape.circle,
                                    border: Border.all(
                                      color: Colors.white.withValues(alpha: 0.24),
                                      width: 0.8,
                                    ),
                                  ),
                                  child: const Icon(
                                    Icons.desktop_windows_outlined,
                                    color: Colors.white,
                                    size: 20,
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),

                // #9 Weak-network auto-reconnect banner (preserves last rendered frame)
                if (viewer.reconnecting)
                  Positioned(
                    top: _hudVisible ? 74 : 14,
                    left: 16,
                    right: 16,
                    child: Center(
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 14,
                          vertical: 8,
                        ),
                        decoration: BoxDecoration(
                          color: Colors.amber.shade800.withValues(alpha: 0.94),
                          borderRadius: BorderRadius.circular(20),
                          border: Border.all(color: Colors.amber.shade200),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const SizedBox(
                              width: 14,
                              height: 14,
                              child: CircularProgressIndicator(
                                strokeWidth: 2,
                                color: Colors.white,
                              ),
                            ),
                            const SizedBox(width: 8),
                            Flexible(
                              child: Text(
                                '网络波动，正在自动重连 (${viewer.reconnectAttempt}/${viewer.reconnectMaxAttempts})... 保留当前画面',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: Colors.white,
                                  fontSize: 12,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  )
                // Remote local user priority notice banner
                else if (viewer.peerLocalOwnerBusy)
                  Positioned(
                    top: _hudVisible ? 74 : 14,
                    left: 0,
                    right: 0,
                    child: Center(
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 14,
                          vertical: 6,
                        ),
                        decoration: BoxDecoration(
                          color: Colors.orange.shade800.withValues(alpha: 0.92),
                          borderRadius: BorderRadius.circular(20),
                        ),
                        child: const Text(
                          '被控端用户正在使用键鼠，已暂停远控输入',
                          style: TextStyle(color: Colors.white, fontSize: 12),
                        ),
                      ),
                    ),
                  ),

                // Lightweight iOS 18 Floating Shortcut Feedback Pill
                if (_shortcutFeedbackText != null)
                  Positioned(
                    top: _hudVisible ? 72 : 16,
                    left: 24,
                    right: 24,
                    child: IgnorePointer(
                      child: Center(
                        child: Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 14,
                            vertical: 6,
                          ),
                          decoration: BoxDecoration(
                            color: const Color(0xE6141418),
                            borderRadius: BorderRadius.circular(99),
                            border: Border.all(
                              color: Colors.white.withValues(alpha: 0.16),
                              width: 0.7,
                            ),
                            boxShadow: [
                              BoxShadow(
                                color: Colors.black.withValues(alpha: 0.42),
                                blurRadius: 14,
                                offset: const Offset(0, 4),
                              ),
                            ],
                          ),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Container(
                                width: 7,
                                height: 7,
                                decoration: const BoxDecoration(
                                  color: RcColors.accent,
                                  shape: BoxShape.circle,
                                ),
                              ),
                              const SizedBox(width: 7),
                              Flexible(
                                child: Text(
                                  _shortcutFeedbackText!,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    color: Colors.white,
                                    fontSize: 12,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),

                // 3. Bottom Control & Shortcut Toolbar (iOS 26 Liquid Glass Split Dock)
                if (_hudVisible && !_inputBarOpen)
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    child: SafeArea(
                      top: false,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (_shortcutBarOpen) ...[
                            _buildShortcutStrip(isLandscapeViewport),
                            const SizedBox(height: 6),
                          ],
                          if (_dockMoreOpen)
                            Padding(
                              padding: const EdgeInsets.only(bottom: 8),
                              child: Align(
                                alignment: isLandscapeViewport
                                    ? Alignment.center
                                    : Alignment.centerRight,
                                child: Padding(
                                  padding: EdgeInsets.only(
                                    right: isLandscapeViewport ? 0 : 14,
                                  ),
                                  child: _buildDockMorePopover(context),
                                ),
                              ),
                            ),
                          Padding(
                            padding: EdgeInsets.fromLTRB(
                              12,
                              0,
                              12,
                              MediaQuery.paddingOf(context).bottom > 0 ? 2 : 10,
                            ),
                            child: _buildIosSplitViewerDock(context),
                          ),
                        ],
                      ),
                    ),
                  ),

                // Invisible 1x1 System-Keyboard Bridge (zero floating UI above keyboard)
                if (_inputBarOpen)
                  Positioned(
                    left: 0,
                    bottom: 0,
                    width: 1,
                    height: 1,
                    child: IgnorePointer(
                      child: Opacity(
                        opacity: 0.0,
                        child: TextField(
                          controller: _inputCtrl,
                          focusNode: _inputFocus,
                          autofocus: true,
                          showCursor: false,
                          enableInteractiveSelection: false,
                          autocorrect: false,
                          enableSuggestions: true,
                          textInputAction: TextInputAction.send,
                          onSubmitted: (_) => _submitInputText(),
                        ),
                      ),
                    ),
                  ),

                // 4. Bottom-Right Edge-Docked Floating Mouse Button / Draggable Rotary Wheel
                if (!_inputBarOpen)
                  _buildFloatingMouseControl(context, viewport),
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _buildFloatingMouseControl(BuildContext context, Size viewport) {
    final padding = MediaQuery.of(context).padding;
    final dockBottom = _resolveMouseDockBottom(
      viewport,
      padding.top,
      padding.bottom,
    );

    if (!_mouseWheelOpen) {
      return Positioned(
        right: padding.right,
        bottom: dockBottom,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onVerticalDragUpdate: (details) {
            final minBottom = _hudVisible
                ? (padding.bottom + (_shortcutBarOpen ? 216.0 : 76.0))
                : (padding.bottom + 20.0);
            final maxBottom = math.max(
              minBottom,
              viewport.height - padding.top - (_hudVisible ? 96.0 : 64.0),
            );
            setState(() {
              _mouseDockBottom =
                  (dockBottom - details.delta.dy).clamp(minBottom, maxBottom);
            });
          },
          onTap: () {
            HapticFeedback.selectionClick();
            setState(() => _mouseWheelOpen = true);
          },
          child: Container(
            width: 44,
            height: 44,
            decoration: BoxDecoration(
              color: Colors.black.withValues(alpha: _hudVisible ? 0.74 : 0.56),
              borderRadius: const BorderRadius.horizontal(
                left: Radius.circular(22),
              ),
              border: const Border(
                left: BorderSide(color: Colors.white24, width: 1.1),
                top: BorderSide(color: Colors.white24, width: 1.1),
                bottom: BorderSide(color: Colors.white24, width: 1.1),
              ),
              boxShadow: [
                BoxShadow(
                  color: Colors.black.withValues(alpha: 0.35),
                  blurRadius: 8,
                  offset: const Offset(-2, 2),
                ),
              ],
            ),
            child: const Center(
              child: Icon(
                Icons.mouse,
                color: Colors.white,
                size: 20,
              ),
            ),
          ),
        ),
      );
    }

    const dialSize = 152.0;
    final minDialBottom = _hudVisible
        ? (padding.bottom + (_shortcutBarOpen ? 216.0 : 76.0))
        : (padding.bottom + 18.0);
    final maxDialBottom = math.max(
      minDialBottom,
      viewport.height - padding.top - (_hudVisible ? 74.0 : 24.0) - dialSize,
    );
    final maxDialRight = math.max(
      12.0,
      viewport.width - padding.left - padding.right - dialSize - 12.0,
    );
    final dialBottom =
        (_wheelBottomOffset ?? (dockBottom - (dialSize - 44) * 0.5))
            .clamp(minDialBottom, maxDialBottom);
    final dialRight = (_wheelRightOffset ?? 12.0).clamp(8.0, maxDialRight);

    return Positioned(
      right: padding.right + dialRight,
      bottom: dialBottom,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {},
        child: SizedBox(
          width: dialSize,
          height: dialSize,
          child: Stack(
            clipBehavior: Clip.none,
            children: [
              // Circular Rotary Scroll Track (Clockwise = Down, Counter-Clockwise = Up)
              Positioned.fill(
                child: Listener(
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: (e) => _onRotaryPointerDown(e, dialSize),
                  onPointerMove: (e) => _onRotaryPointerMove(e, dialSize),
                  onPointerUp: (e) => _onRotaryPointerUp(e, dialSize),
                  onPointerCancel: (_) => _resetRotaryWheelState(),
                  child: Container(
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: Colors.black.withValues(alpha: 0.78),
                      border: Border.all(color: Colors.white24, width: 1.2),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(alpha: 0.48),
                          blurRadius: 16,
                          offset: const Offset(0, 4),
                        ),
                      ],
                    ),
                    child: CustomPaint(
                      painter: _RotaryScrollWheelPainter(
                        knobAngle: _rotaryKnobAngle,
                        dragging: _rotaryDragging,
                        spinDir: _rotarySpinDir,
                      ),
                    ),
                  ),
                ),
              ),

              // Subtle top/bottom micro-scroll markers (visual cues; touch passes through to Listener)
              const Positioned(
                top: 9,
                left: 0,
                right: 0,
                child: IgnorePointer(
                  child: Center(
                    child: Icon(
                      Icons.keyboard_arrow_up,
                      color: Colors.white60,
                      size: 16,
                    ),
                  ),
                ),
              ),
              const Positioned(
                bottom: 9,
                left: 0,
                right: 0,
                child: IgnorePointer(
                  child: Center(
                    child: Icon(
                      Icons.keyboard_arrow_down,
                      color: Colors.white60,
                      size: 16,
                    ),
                  ),
                ),
              ),

              // Center button: Middle Click (tap = middle click; drag = move wheel freely #1)
              Center(
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onPanUpdate: (details) {
                    setState(() {
                      _wheelRightOffset = (dialRight - details.delta.dx)
                          .clamp(8.0, maxDialRight);
                      _wheelBottomOffset = (dialBottom - details.delta.dy)
                          .clamp(minDialBottom, maxDialBottom);
                    });
                  },
                  child: Material(
                    color: Colors.white.withValues(alpha: 0.14),
                    shape: const CircleBorder(),
                    child: InkWell(
                      customBorder: const CircleBorder(),
                      onTap: () {
                        HapticFeedback.lightImpact();
                        widget.controller.sendClick(_cursorX, _cursorY, button: 2);
                      },
                      child: Container(
                        width: 54,
                        height: 54,
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          border: Border.all(
                            color: Colors.white30,
                            width: 1.0,
                          ),
                        ),
                        child: const Center(
                          child: Text(
                            '中键',
                            style: TextStyle(
                              color: Colors.white,
                              fontSize: 11.5,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),

              // Top-left rim badge: Drag handle to reposition wheel anywhere (#1)
              Positioned(
                top: -2,
                left: -2,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onPanUpdate: (details) {
                    setState(() {
                      _wheelRightOffset = (dialRight - details.delta.dx)
                          .clamp(8.0, maxDialRight);
                      _wheelBottomOffset = (dialBottom - details.delta.dy)
                          .clamp(minDialBottom, maxDialBottom);
                    });
                  },
                  child: Container(
                    width: 28,
                    height: 28,
                    decoration: BoxDecoration(
                      color: Colors.black.withValues(alpha: 0.88),
                      shape: BoxShape.circle,
                      border: Border.all(color: Colors.white30, width: 1.0),
                    ),
                    child: const Icon(
                      Icons.open_with,
                      color: Colors.white70,
                      size: 14,
                    ),
                  ),
                ),
              ),

              // Top-right rim badge: Collapse back to docked mouse icon
              Positioned(
                top: -2,
                right: -2,
                child: Material(
                  color: Colors.black.withValues(alpha: 0.88),
                  shape: const CircleBorder(),
                  child: InkWell(
                    customBorder: const CircleBorder(),
                    onTap: () {
                      _resetRotaryWheelState();
                      HapticFeedback.selectionClick();
                      setState(() => _mouseWheelOpen = false);
                    },
                    child: Container(
                      width: 28,
                      height: 28,
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        border: Border.all(color: Colors.white30, width: 1.0),
                      ),
                      child: const Icon(
                        Icons.close,
                        color: Colors.white,
                        size: 15,
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildLinkBadge(ViewerSessionModel viewer) {
    final isP2p = viewer.linkMode == 'p2p';
    final isRelay = viewer.linkMode == 'relay';
    final color = isP2p
        ? Colors.green
        : isRelay
            ? Colors.amber.shade700
            : Colors.blueGrey;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.24),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: color),
      ),
      child: Text(
        viewer.linkModeLabel.isEmpty ? '协商中' : viewer.linkModeLabel,
        style: TextStyle(
          color: isRelay ? Colors.amber.shade200 : Colors.white,
          fontSize: 11,
          fontWeight: FontWeight.w600,
        ),
      ),
    );
  }

  Widget _buildShortcutStrip(bool isLandscapeViewport) {
    final filtered = widget.controller.shortcuts
        .where((s) => s.matchesCategory(_activeShortcutCategory))
        .toList();

    final card = ClipRRect(
      borderRadius: BorderRadius.circular(18),
      child: BackdropFilter(
        filter: ui.ImageFilter.blur(sigmaX: 18, sigmaY: 18),
        child: Container(
          padding: const EdgeInsets.fromLTRB(9, 7, 9, 8),
          decoration: BoxDecoration(
            color: const Color(0xCC1C1C20),
            borderRadius: BorderRadius.circular(18),
            border: Border.all(
              color: Colors.white.withValues(alpha: 0.14),
              width: 0.7,
            ),
            boxShadow: [
              BoxShadow(
                color: Colors.black.withValues(alpha: 0.42),
                blurRadius: 18,
                offset: const Offset(0, 6),
              ),
            ],
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Top bar: iOS 18 Segmented Categories + Custom & Manage actions
              Row(
                children: [
                  Expanded(
                    child: SingleChildScrollView(
                      scrollDirection: Axis.horizontal,
                      child: Container(
                        padding: const EdgeInsets.all(2.5),
                        decoration: BoxDecoration(
                          color: const Color(0x3D767680),
                          borderRadius: BorderRadius.circular(10),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: CustomShortcut.filterCategories.map((cat) {
                            final active = _activeShortcutCategory == cat;
                            return GestureDetector(
                              onTap: () {
                                HapticFeedback.selectionClick();
                                setState(() => _activeShortcutCategory = cat);
                              },
                              child: AnimatedContainer(
                                duration: const Duration(milliseconds: 160),
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 9,
                                  vertical: 3.5,
                                ),
                                decoration: BoxDecoration(
                                  color: active
                                      ? const Color(0xB3636366)
                                      : Colors.transparent,
                                  borderRadius: BorderRadius.circular(7.5),
                                ),
                                child: Text(
                                  cat,
                                  style: TextStyle(
                                    color: active
                                        ? Colors.white
                                        : const Color(0x99EBEBF5),
                                    fontSize: 11,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                              ),
                            );
                          }).toList(),
                        ),
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  _stripActionPill(
                    label: '+ 自定义',
                    highlight: true,
                    onTap: () => showCustomShortcutBuilderSheet(
                      context,
                      controller: widget.controller,
                    ),
                  ),
                  const SizedBox(width: 5),
                  _stripActionPill(
                    label: '管理',
                    onTap: () => showCustomShortcutManagerSheet(
                      context,
                      controller: widget.controller,
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 6),

              // Row 1: Sticky modifiers + frequent single keys
              SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  children: [
                    _keyChip(
                      'Ctrl',
                      active: _modCtrl,
                      onTap: () => _toggleModifier('ctrl'),
                    ),
                    _keyChip(
                      'Alt',
                      active: _modAlt,
                      onTap: () => _toggleModifier('alt'),
                    ),
                    _keyChip(
                      'Shift',
                      active: _modShift,
                      onTap: () => _toggleModifier('shift'),
                    ),
                    _keyChip(
                      'Win',
                      active: _modWin,
                      onTap: () => _toggleModifier('win'),
                    ),
                    const SizedBox(width: 5),
                    _keyChip(
                      'Esc',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.escape),
                    ),
                    _keyChip(
                      'Tab',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.tab),
                    ),
                    _keyChip(
                      'Enter',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.enter),
                    ),
                    _keyChip(
                      'BS',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.backspace),
                    ),
                    _keyChip(
                      'Del',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.delete),
                    ),
                    _keyChip(
                      '↑',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.up),
                    ),
                    _keyChip(
                      '↓',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.down),
                    ),
                    _keyChip(
                      '←',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.left),
                    ),
                    _keyChip(
                      '→',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.right),
                    ),
                    _keyChip(
                      'Home',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.home),
                    ),
                    _keyChip(
                      'End',
                      onTap: () => _sendKeyWithActiveModifiers(WinVk.end),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 6),

              // Row 2: Custom & Preset Shortcuts (tap = trigger, long-press = edit)
              SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  children: [
                    for (final sc in filtered)
                      _customShortcutChip(sc),
                    _addShortcutTailChip(),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );

    return Align(
      alignment: isLandscapeViewport ? Alignment.center : Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: isLandscapeViewport ? 680 : double.infinity,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: card,
        ),
      ),
    );
  }

  Widget _stripActionPill({
    required String label,
    bool highlight = false,
    required VoidCallback onTap,
  }) {
    return Material(
      color: highlight
          ? RcColors.accent.withValues(alpha: 0.24)
          : Colors.white.withValues(alpha: 0.10),
      borderRadius: BorderRadius.circular(99),
      child: InkWell(
        borderRadius: BorderRadius.circular(99),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(99),
            border: Border.all(
              color: highlight
                  ? RcColors.accent.withValues(alpha: 0.58)
                  : Colors.white.withValues(alpha: 0.16),
              width: 0.6,
            ),
          ),
          child: Text(
            label,
            style: TextStyle(
              color: highlight ? const Color(0xFFFF7A93) : Colors.white,
              fontSize: 11,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ),
    );
  }

  Widget _customShortcutChip(CustomShortcut sc) {
    final Color bg;
    final Color border;
    final Color textColor;
    if (sc.danger) {
      bg = const Color(0x3DFF453A);
      border = const Color(0x8CFF453A);
      textColor = const Color(0xFFFFD0CD);
    } else if (sc.isMacro) {
      bg = const Color(0x38FF9F0A);
      border = const Color(0x85FF9F0A);
      textColor = Colors.white;
    } else if (sc.custom) {
      bg = RcColors.accent.withValues(alpha: 0.24);
      border = RcColors.accent.withValues(alpha: 0.54);
      textColor = Colors.white;
    } else {
      bg = Colors.white.withValues(alpha: 0.13);
      border = Colors.white.withValues(alpha: 0.16);
      textColor = Colors.white;
    }

    return Padding(
      padding: const EdgeInsets.only(right: 6),
      child: Material(
        color: bg,
        borderRadius: BorderRadius.circular(11),
        child: InkWell(
          borderRadius: BorderRadius.circular(11),
          onTap: () => _triggerCustomShortcut(sc),
          onLongPress: sc.special == null
              ? () {
                  HapticFeedback.mediumImpact();
                  showCustomShortcutBuilderSheet(
                    context,
                    controller: widget.controller,
                    editing: sc,
                  );
                }
              : null,
          child: Container(
            padding: EdgeInsets.symmetric(
              horizontal: 10,
              vertical: sc.showFormulaSubtitle ? 4.5 : 8,
            ),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(11),
              border: Border.all(color: border, width: 0.6),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  sc.displayTitle,
                  style: TextStyle(
                    color: textColor,
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                    height: 1.15,
                  ),
                ),
                if (sc.showFormulaSubtitle) ...[
                  const SizedBox(height: 1.5),
                  Text(
                    sc.formula,
                    style: TextStyle(
                      color: Colors.white.withValues(alpha: 0.68),
                      fontSize: 9.5,
                      fontWeight: FontWeight.w500,
                      height: 1.1,
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _addShortcutTailChip() {
    return Material(
      color: RcColors.accent.withValues(alpha: 0.12),
      borderRadius: BorderRadius.circular(11),
      child: InkWell(
        borderRadius: BorderRadius.circular(11),
        onTap: () => showCustomShortcutBuilderSheet(
          context,
          controller: widget.controller,
        ),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(11),
            border: Border.all(
              color: RcColors.accent.withValues(alpha: 0.58),
              width: 0.8,
            ),
          ),
          child: const Text(
            '+ 添加',
            style: TextStyle(
              color: Color(0xFFFF7A93),
              fontSize: 11.5,
              fontWeight: FontWeight.w700,
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildIosSplitViewerDock(BuildContext context) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.center,
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: Container(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(999),
              boxShadow: [
                BoxShadow(
                  color: Colors.black.withValues(alpha: 0.50),
                  blurRadius: 28,
                  offset: const Offset(0, 10),
                ),
              ],
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(999),
              child: BackdropFilter(
                filter: ui.ImageFilter.blur(sigmaX: 26, sigmaY: 26),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 6,
                    vertical: 5,
                  ),
                  decoration: BoxDecoration(
                    color: const Color(0xB31C1C22),
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(
                      color: Colors.white.withValues(alpha: 0.22),
                      width: 0.7,
                    ),
                  ),
                  child: SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        _iosDockPillBtn(
                          icon: _mode == _TouchControlMode.trackpad
                              ? Icons.mouse_outlined
                              : Icons.touch_app_outlined,
                          label:
                              _mode == _TouchControlMode.trackpad ? '触控板' : '直触',
                          softActive: true,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            final nextMode = _mode == _TouchControlMode.trackpad
                                ? _TouchControlMode.direct
                                : _TouchControlMode.trackpad;
                            setState(() {
                              _mode = nextMode;
                              _dockMoreOpen = false;
                            });
                            widget.controller.setCursorOverlay(
                              nextMode == _TouchControlMode.direct,
                            );
                          },
                        ),
                        _iosDockPillBtn(
                          icon: Icons.keyboard_alt_outlined,
                          label: '输入',
                          active: _inputBarOpen,
                          onTap: () {
                            setState(() => _dockMoreOpen = false);
                            _openInputBar();
                          },
                        ),
                        _iosDockPillBtn(
                          icon: Icons.ads_click,
                          label: '右键',
                          onTap: () {
                            HapticFeedback.selectionClick();
                            setState(() => _dockMoreOpen = false);
                            widget.controller
                                .sendClick(_cursorX, _cursorY, button: 1);
                            _showShortcutFeedback('已发送鼠标右键');
                          },
                        ),
                        _iosDockPillBtn(
                          icon: Icons.keyboard_command_key_rounded,
                          label: '快捷键',
                          active: _shortcutBarOpen,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            setState(() {
                              _dockMoreOpen = false;
                              _shortcutBarOpen = !_shortcutBarOpen;
                            });
                          },
                        ),
                        _iosDockPillBtn(
                          icon: _dragLockActive
                              ? Icons.lock_open_rounded
                              : Icons.lock_outline_rounded,
                          label: _dragLockActive ? '松开' : '拖拽锁',
                          warnActive: _dragLockActive,
                          onTap: () {
                            HapticFeedback.selectionClick();
                            setState(() => _dockMoreOpen = false);
                            _toggleDragLock();
                          },
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
        const SizedBox(width: 9),
        // Detached Circular Glass Orb (More: Clipboard / Hide Floating HUD)
        Container(
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            boxShadow: [
              BoxShadow(
                color: Colors.black.withValues(alpha: 0.50),
                blurRadius: 28,
                offset: const Offset(0, 10),
              ),
            ],
          ),
          child: ClipOval(
            child: BackdropFilter(
              filter: ui.ImageFilter.blur(sigmaX: 26, sigmaY: 26),
              child: Material(
                color: _dockMoreOpen
                    ? RcColors.accent
                    : const Color(0xB31C1C22),
                shape: const CircleBorder(),
                child: InkWell(
                  customBorder: const CircleBorder(),
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(() => _dockMoreOpen = !_dockMoreOpen);
                  },
                  child: Container(
                    width: 48,
                    height: 48,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: Colors.white.withValues(
                          alpha: _dockMoreOpen ? 0.34 : 0.22,
                        ),
                        width: 0.7,
                      ),
                    ),
                    child: const Icon(
                      Icons.more_horiz_rounded,
                      color: Colors.white,
                      size: 22,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _iosDockPillBtn({
    required IconData icon,
    required String label,
    bool active = false,
    bool softActive = false,
    bool warnActive = false,
    required VoidCallback onTap,
  }) {
    final Color bg;
    if (warnActive) {
      bg = const Color(0xEBFF9F0A);
    } else if (active) {
      bg = RcColors.accent;
    } else if (softActive) {
      bg = Colors.white.withValues(alpha: 0.13);
    } else {
      bg = Colors.transparent;
    }

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 1.5),
      child: Material(
        color: bg,
        borderRadius: BorderRadius.circular(999),
        child: InkWell(
          borderRadius: BorderRadius.circular(999),
          onTap: onTap,
          child: Container(
            constraints: const BoxConstraints(minWidth: 50),
            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6.5),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(icon, color: Colors.white, size: 18),
                const SizedBox(height: 2.5),
                Text(
                  label,
                  maxLines: 1,
                  style: const TextStyle(
                    color: Colors.white,
                    fontSize: 9.5,
                    fontWeight: FontWeight.w600,
                    height: 1.0,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildDockMorePopover(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(20),
        boxShadow: [
          BoxShadow(
            color: Colors.black.withValues(alpha: 0.54),
            blurRadius: 28,
            offset: const Offset(0, 10),
          ),
        ],
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(20),
        child: BackdropFilter(
          filter: ui.ImageFilter.blur(sigmaX: 28, sigmaY: 28),
          child: Container(
            width: 146,
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: const Color(0xD61C1C22),
              borderRadius: BorderRadius.circular(20),
              border: Border.all(
                color: Colors.white.withValues(alpha: 0.22),
                width: 0.7,
              ),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _popoverRow(
                  icon: Icons.content_paste_go_rounded,
                  label: '传剪贴板',
                  onTap: () async {
                    setState(() => _dockMoreOpen = false);
                    final ok = await widget.controller
                        .pushLocalClipboardToRemote();
                    if (mounted) {
                      _showShortcutFeedback(
                        ok ? '已推送剪贴板至远端电脑' : '本机剪贴板暂无文本',
                      );
                    }
                  },
                ),
                const SizedBox(height: 2),
                _popoverRow(
                  icon: Icons.keyboard_arrow_down_rounded,
                  label: '收起悬浮栏',
                  onTap: () {
                    HapticFeedback.selectionClick();
                    setState(() {
                      _dockMoreOpen = false;
                      _shortcutBarOpen = false;
                      _hudVisible = false;
                    });
                  },
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _popoverRow({
    required IconData icon,
    required String label,
    required VoidCallback onTap,
  }) {
    return Material(
      color: Colors.transparent,
      borderRadius: BorderRadius.circular(13),
      child: InkWell(
        borderRadius: BorderRadius.circular(13),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 9),
          child: Row(
            children: [
              Icon(icon, color: Colors.white, size: 17),
              const SizedBox(width: 8),
              Text(
                label,
                style: const TextStyle(
                  color: Colors.white,
                  fontSize: 12.5,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _keyChip(
    String label, {
    bool active = false,
    bool danger = false,
    required VoidCallback onTap,
  }) {
    final bg = danger
        ? Colors.red.shade700.withValues(alpha: 0.85)
        : active
            ? RcColors.accent
            : Colors.white.withValues(alpha: 0.14);
    return Padding(
      padding: const EdgeInsets.only(right: 6),
      child: Material(
        color: bg,
        borderRadius: BorderRadius.circular(8),
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            child: Text(
              label,
              style: const TextStyle(
                color: Colors.white,
                fontSize: 12,
                fontWeight: FontWeight.w500,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _MobileFileTransferSheet extends StatefulWidget {
  final RcController controller;

  const _MobileFileTransferSheet({required this.controller});

  @override
  State<_MobileFileTransferSheet> createState() =>
      _MobileFileTransferSheetState();
}

class _MobileFileTransferSheetState extends State<_MobileFileTransferSheet> {
  int _tab = 0; // 0 = Remote PC, 1 = Local Phone
  String _localDir = '';
  List<FileSystemEntity> _localEntries = [];
  String? _localError;

  @override
  void initState() {
    super.initState();
    _localDir = widget.controller.localDownloadDir;
    _loadLocalDir(_localDir);
  }

  void _loadLocalDir(String path) {
    try {
      final dir = Directory(path);
      if (!dir.existsSync()) {
        setState(() {
          _localDir = path;
          _localEntries = [];
          _localError = '目录不存在或无访问权限';
        });
        return;
      }
      final items = dir.listSync(followLinks: false);
      items.sort((a, b) {
        final aDir = a is Directory ? 0 : 1;
        final bDir = b is Directory ? 0 : 1;
        if (aDir != bDir) return aDir.compareTo(bDir);
        return a.path.toLowerCase().compareTo(b.path.toLowerCase());
      });
      setState(() {
        _localDir = path;
        _localEntries = items;
        _localError = null;
      });
    } catch (e) {
      setState(() {
        _localDir = path;
        _localEntries = [];
        _localError = '无法读取目录: $e';
      });
    }
  }

  String _parentRemotePath(String cur) {
    final trimmed = cur.trim();
    if (trimmed.isEmpty) return '';
    final clean = trimmed.replaceAll('/', '\\');
    if (clean.length <= 3 && clean.endsWith(':\\')) return '';
    final withoutTrailing =
        clean.endsWith('\\') ? clean.substring(0, clean.length - 1) : clean;
    final idx = withoutTrailing.lastIndexOf('\\');
    if (idx < 0) return '';
    if (idx == 2 && withoutTrailing[1] == ':') {
      return '${withoutTrailing.substring(0, 2)}\\';
    }
    return withoutTrailing.substring(0, idx);
  }

  String _formatSize(int bytes) {
    if (bytes >= 1024 * 1024 * 1024) {
      return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
    }
    if (bytes >= 1024 * 1024) {
      return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
    }
    if (bytes >= 1024) {
      return '${(bytes / 1024).toStringAsFixed(1)} KB';
    }
    return '$bytes B';
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final viewer = widget.controller.state.viewer;
        final remotePath = viewer?.remotePath ?? '';
        final remoteEntries = viewer?.remoteEntries ?? const [];
        final transfers = viewer?.transfers ?? const [];
        final activeTransfers =
            transfers.where((t) => t.status == 'in_progress').toList();

        return SafeArea(
          child: SizedBox(
            height: MediaQuery.of(context).size.height * 0.72,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(14, 12, 14, 10),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      const Icon(Icons.swap_horiz,
                          color: Colors.white, size: 20),
                      const SizedBox(width: 8),
                      const Text(
                        '双向文件传输',
                        style: TextStyle(
                          color: Colors.white,
                          fontSize: 15,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                      const Spacer(),
                      IconButton(
                        icon: const Icon(Icons.close,
                            color: Colors.white70, size: 20),
                        onPressed: () => Navigator.pop(context),
                      ),
                    ],
                  ),
                  Row(
                    children: [
                      ChoiceChip(
                        label: const Text('远端电脑'),
                        selected: _tab == 0,
                        onSelected: (_) => setState(() => _tab = 0),
                      ),
                      const SizedBox(width: 8),
                      ChoiceChip(
                        label: const Text('手机本机'),
                        selected: _tab == 1,
                        onSelected: (_) {
                          setState(() => _tab = 1);
                          _loadLocalDir(_localDir);
                        },
                      ),
                      const Spacer(),
                      if (_tab == 0)
                        IconButton(
                          tooltip: '刷新远端目录',
                          icon: const Icon(Icons.refresh,
                              color: Colors.white70, size: 19),
                          onPressed: () =>
                              widget.controller.fileListRemote(remotePath),
                        ),
                    ],
                  ),
                  if (activeTransfers.isNotEmpty) ...[
                    const SizedBox(height: 6),
                    Container(
                      padding: const EdgeInsets.all(8),
                      decoration: BoxDecoration(
                        color: Colors.white.withValues(alpha: 0.08),
                        borderRadius: BorderRadius.circular(10),
                        border: Border.all(
                            color: RcColors.accent.withValues(alpha: 0.45)),
                      ),
                      child: Column(
                        children: activeTransfers.take(2).map((t) {
                          final pct = (t.progress * 100).round();
                          return Padding(
                            padding: const EdgeInsets.symmetric(vertical: 2),
                            child: Row(
                              children: [
                                Icon(
                                  t.direction == 'download'
                                      ? Icons.download
                                      : Icons.upload,
                                  color: RcColors.accentLight,
                                  size: 16,
                                ),
                                const SizedBox(width: 6),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        '${t.fileName} ($pct%)',
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: const TextStyle(
                                          color: Colors.white,
                                          fontSize: 12,
                                        ),
                                      ),
                                      const SizedBox(height: 3),
                                      LinearProgressIndicator(
                                        value: t.progress,
                                        color: RcColors.accent,
                                        backgroundColor: Colors.white12,
                                        minHeight: 4,
                                      ),
                                    ],
                                  ),
                                ),
                                IconButton(
                                  tooltip: '取消传输',
                                  icon: const Icon(Icons.cancel_outlined,
                                      color: Colors.redAccent, size: 18),
                                  onPressed: () => widget.controller
                                      .fileCancel(t.transferId),
                                ),
                              ],
                            ),
                          );
                        }).toList(),
                      ),
                    ),
                  ],
                  const SizedBox(height: 8),
                  if (_tab == 0)
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Row(
                            children: [
                              if (remotePath.isNotEmpty)
                                IconButton(
                                  tooltip: '返回上级',
                                  icon: const Icon(Icons.arrow_upward,
                                      color: Colors.white70, size: 18),
                                  onPressed: () => widget.controller
                                      .fileListRemote(
                                          _parentRemotePath(remotePath)),
                                ),
                              Expanded(
                                child: Text(
                                  remotePath.isEmpty ? '此电脑 (磁盘列表)' : remotePath,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    color: Colors.white70,
                                    fontSize: 12,
                                  ),
                                ),
                              ),
                            ],
                          ),
                          Expanded(
                            child: viewer?.remoteLoading == true
                                ? const Center(
                                    child: CircularProgressIndicator())
                                : viewer?.remoteError != null
                                    ? Center(
                                        child: Text(
                                          viewer!.remoteError!,
                                          style: const TextStyle(
                                              color: Colors.redAccent),
                                        ),
                                      )
                                    : ListView.separated(
                                        itemCount: remoteEntries.length,
                                        separatorBuilder: (_, __) =>
                                            const Divider(
                                                height: 1,
                                                color: Colors.white10),
                                        itemBuilder: (ctx, i) {
                                          final entry = remoteEntries[i];
                                          return ListTile(
                                            dense: true,
                                            contentPadding:
                                                const EdgeInsets.symmetric(
                                                    horizontal: 4),
                                            leading: Icon(
                                              entry.isDir
                                                  ? Icons.folder
                                                  : Icons
                                                      .insert_drive_file_outlined,
                                              color: entry.isDir
                                                  ? Colors.amber
                                                  : Colors.white70,
                                              size: 20,
                                            ),
                                            title: Text(
                                              entry.name,
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                              style: const TextStyle(
                                                color: Colors.white,
                                                fontSize: 13,
                                              ),
                                            ),
                                            subtitle: entry.isDir
                                                ? null
                                                : Text(
                                                    _formatSize(entry.size),
                                                    style: const TextStyle(
                                                      color: Colors.white54,
                                                      fontSize: 11,
                                                    ),
                                                  ),
                                            trailing: entry.isDir
                                                ? const Icon(
                                                    Icons.chevron_right,
                                                    color: Colors.white38,
                                                    size: 18,
                                                  )
                                                : IconButton(
                                                    tooltip: '下载到手机',
                                                    icon: const Icon(
                                                      Icons.download_outlined,
                                                      color:
                                                          RcColors.accentLight,
                                                      size: 20,
                                                    ),
                                                    onPressed: () {
                                                      widget.controller
                                                          .fileDownload(
                                                              entry.path);
                                                      ScaffoldMessenger.of(
                                                              context)
                                                          .showSnackBar(
                                                        SnackBar(
                                                          duration:
                                                              const Duration(
                                                                  seconds: 1),
                                                          content: Text(
                                                              '开始下载: ${entry.name}'),
                                                        ),
                                                      );
                                                    },
                                                  ),
                                            onTap: entry.isDir
                                                ? () => widget.controller
                                                    .fileListRemote(entry.path)
                                                : null,
                                          );
                                        },
                                      ),
                          ),
                        ],
                      ),
                    )
                  else
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          SingleChildScrollView(
                            scrollDirection: Axis.horizontal,
                            child: Row(
                              children: [
                                ActionChip(
                                  label: const Text('应用下载'),
                                  onPressed: () => _loadLocalDir(
                                      widget.controller.localDownloadDir),
                                ),
                                if (Platform.isAndroid) ...[
                                  const SizedBox(width: 6),
                                  ActionChip(
                                    label: const Text('手机 Download'),
                                    onPressed: () => _loadLocalDir(
                                        '/storage/emulated/0/Download'),
                                  ),
                                  const SizedBox(width: 6),
                                  ActionChip(
                                    label: const Text('相册 DCIM'),
                                    onPressed: () => _loadLocalDir(
                                        '/storage/emulated/0/DCIM/Camera'),
                                  ),
                                ],
                              ],
                            ),
                          ),
                          const SizedBox(height: 4),
                          Text(
                            '上传目标: ${remotePath.isEmpty ? "远端默认下载目录" : remotePath}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: Colors.white54,
                              fontSize: 11,
                            ),
                          ),
                          const SizedBox(height: 4),
                          Expanded(
                            child: _localError != null
                                ? Center(
                                    child: Text(
                                      _localError!,
                                      style: const TextStyle(
                                          color: Colors.white60, fontSize: 12),
                                    ),
                                  )
                                : _localEntries.isEmpty
                                    ? const Center(
                                        child: Text(
                                          '当前目录暂无文件',
                                          style: TextStyle(
                                              color: Colors.white54,
                                              fontSize: 12),
                                        ),
                                      )
                                    : ListView.separated(
                                        itemCount: _localEntries.length,
                                        separatorBuilder: (_, __) =>
                                            const Divider(
                                                height: 1,
                                                color: Colors.white10),
                                        itemBuilder: (ctx, i) {
                                          final ent = _localEntries[i];
                                          final isDir = ent is Directory;
                                          final name = ent.path
                                              .split(Platform.pathSeparator)
                                              .last;
                                          final size = isDir
                                              ? 0
                                              : (ent as File).lengthSync();
                                          return ListTile(
                                            dense: true,
                                            contentPadding:
                                                const EdgeInsets.symmetric(
                                                    horizontal: 4),
                                            leading: Icon(
                                              isDir
                                                  ? Icons.folder
                                                  : Icons
                                                      .insert_drive_file_outlined,
                                              color: isDir
                                                  ? Colors.amber
                                                  : Colors.white70,
                                              size: 20,
                                            ),
                                            title: Text(
                                              name,
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                              style: const TextStyle(
                                                color: Colors.white,
                                                fontSize: 13,
                                              ),
                                            ),
                                            subtitle: isDir
                                                ? null
                                                : Text(
                                                    _formatSize(size),
                                                    style: const TextStyle(
                                                      color: Colors.white54,
                                                      fontSize: 11,
                                                    ),
                                                  ),
                                            trailing: isDir
                                                ? const Icon(
                                                    Icons.chevron_right,
                                                    color: Colors.white38,
                                                    size: 18,
                                                  )
                                                : IconButton(
                                                    tooltip: '上传到远端电脑',
                                                    icon: const Icon(
                                                      Icons.upload_outlined,
                                                      color: Colors.greenAccent,
                                                      size: 20,
                                                    ),
                                                    onPressed: () {
                                                      widget.controller
                                                          .fileUpload(ent.path,
                                                              remotePath);
                                                      ScaffoldMessenger.of(
                                                              context)
                                                          .showSnackBar(
                                                        SnackBar(
                                                          duration:
                                                              const Duration(
                                                                  seconds: 1),
                                                          content: Text(
                                                              '开始上传: $name'),
                                                        ),
                                                      );
                                                    },
                                                  ),
                                            onTap: isDir
                                                ? () => _loadLocalDir(ent.path)
                                                : null,
                                          );
                                        },
                                      ),
                          ),
                        ],
                      ),
                    ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class _RotaryScrollWheelPainter extends CustomPainter {
  final double knobAngle;
  final bool dragging;
  final int spinDir; // -1 = clockwise (down), 1 = counter-clockwise (up), 0 = idle

  const _RotaryScrollWheelPainter({
    required this.knobAngle,
    required this.dragging,
    required this.spinDir,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width * 0.5, size.height * 0.5);
    final trackR = size.width * 0.5 - 24.0;

    // 1. Subtle recessed circular jog-wheel track
    canvas.drawCircle(
      center,
      trackR,
      Paint()
        ..color = Colors.white.withValues(alpha: 0.08)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 26.0,
    );

    // 2. 24 radial tactile tick marks along the wheel rim
    final tickPaint = Paint()
      ..color = Colors.white.withValues(alpha: 0.18)
      ..strokeWidth = 1.1
      ..strokeCap = StrokeCap.round;
    for (var i = 0; i < 24; i++) {
      final a = (i / 24.0) * 2 * math.pi;
      final isMajor = i % 6 == 0;
      final r1 = trackR - (isMajor ? 10.0 : 7.0);
      final r2 = trackR + (isMajor ? 10.0 : 7.0);
      canvas.drawLine(
        Offset(center.dx + r1 * math.cos(a), center.dy + r1 * math.sin(a)),
        Offset(center.dx + r2 * math.cos(a), center.dy + r2 * math.sin(a)),
        tickPaint,
      );
    }

    // 3. Active spin direction glow arc behind the orbiting knob
    if (dragging && spinDir != 0) {
      final arcColor = spinDir < 0
          ? RcColors.accent.withValues(alpha: 0.65) // Clockwise -> Down
          : Colors.lightBlueAccent.withValues(alpha: 0.65); // CCW -> Up
      final sweep = spinDir < 0 ? -0.95 : 0.95;
      canvas.drawArc(
        Rect.fromCircle(center: center, radius: trackR),
        knobAngle,
        sweep,
        false,
        Paint()
          ..color = arcColor
          ..style = PaintingStyle.stroke
          ..strokeWidth = 10.0
          ..strokeCap = StrokeCap.round,
      );
    }

    // 4. Orbiting tactile knob handle on the circular track
    final knobCenter = Offset(
      center.dx + trackR * math.cos(knobAngle),
      center.dy + trackR * math.sin(knobAngle),
    );
    if (dragging) {
      canvas.drawCircle(
        knobCenter,
        13.0,
        Paint()
          ..color = (spinDir > 0 ? Colors.lightBlueAccent : RcColors.accent)
              .withValues(alpha: 0.35),
      );
    }
    canvas.drawCircle(
      knobCenter,
      8.5,
      Paint()
        ..color = dragging
            ? (spinDir > 0 ? Colors.lightBlueAccent : RcColors.accentLight)
            : RcColors.accent.withValues(alpha: 0.90),
    );
    canvas.drawCircle(
      knobCenter,
      8.5,
      Paint()
        ..color = Colors.white.withValues(alpha: 0.85)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.6,
    );
  }

  @override
  bool shouldRepaint(covariant _RotaryScrollWheelPainter oldDelegate) {
    return oldDelegate.knobAngle != knobAngle ||
        oldDelegate.dragging != dragging ||
        oldDelegate.spinDir != spinDir;
  }
}

class _RemoteFramePainter extends CustomPainter {
  final ui.Image? image;
  final Rect videoRect;
  final bool showVirtualCursor;
  final Offset cursorNorm;
  final bool dragLockActive;

  const _RemoteFramePainter({
    required this.image,
    required this.videoRect,
    required this.showVirtualCursor,
    required this.cursorNorm,
    required this.dragLockActive,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final img = image;
    if (img != null) {
      final src = Rect.fromLTWH(0, 0, img.width.toDouble(), img.height.toDouble());
      final paint = Paint()..filterQuality = FilterQuality.medium;
      canvas.drawImageRect(img, src, videoRect, paint);
    }

    if (showVirtualCursor && videoRect.width > 10 && videoRect.height > 10) {
      final cx = videoRect.left + cursorNorm.dx * videoRect.width;
      final cy = videoRect.top + cursorNorm.dy * videoRect.height;

      // Draw crisp arrow pointer with dark outline so it stands out on both light & dark PC screens
      final arrow = Path()
        ..moveTo(cx, cy)
        ..lineTo(cx, cy + 20)
        ..lineTo(cx + 5.5, cy + 15.2)
        ..lineTo(cx + 10, cy + 23)
        ..lineTo(cx + 13, cy + 21.4)
        ..lineTo(cx + 8.5, cy + 13.8)
        ..lineTo(cx + 15, cy + 13.8)
        ..close();

      final strokePaint = Paint()
        ..color = Colors.black87
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.2
        ..strokeJoin = StrokeJoin.round;
      final fillPaint = Paint()
        ..color = dragLockActive ? RcColors.accentLight : Colors.white
        ..style = PaintingStyle.fill;

      canvas.drawPath(arrow, strokePaint);
      canvas.drawPath(arrow, fillPaint);

      if (dragLockActive) {
        canvas.drawCircle(
          Offset(cx, cy),
          6,
          Paint()
            ..color = RcColors.accent.withValues(alpha: 0.65)
            ..style = PaintingStyle.stroke
            ..strokeWidth = 2.0,
        );
      }
    }
  }

  @override
  bool shouldRepaint(covariant _RemoteFramePainter oldDelegate) {
    return oldDelegate.image != image ||
        oldDelegate.videoRect != videoRect ||
        oldDelegate.showVirtualCursor != showVirtualCursor ||
        oldDelegate.cursorNorm != cursorNorm ||
        oldDelegate.dragLockActive != dragLockActive;
  }
}
