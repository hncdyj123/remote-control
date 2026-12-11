import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import '../controllers/rc_controller.dart';
import '../models/app_state.dart';
import '../theme/app_theme.dart';

enum _TouchControlMode { trackpad, direct }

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
  bool _dragLockActive = false;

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
  }

  @override
  void dispose() {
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

  void _showTextInputDialog() {
    final ctrl = TextEditingController();
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => Padding(
        padding: EdgeInsets.only(
          left: 16,
          right: 16,
          top: 16,
          bottom: MediaQuery.of(ctx).viewInsets.bottom + 16,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                const Icon(Icons.keyboard),
                const SizedBox(width: 8),
                const Text(
                  '输入文本发送到远端电脑',
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600),
                ),
                const Spacer(),
                IconButton(
                  tooltip: '退格',
                  icon: const Icon(Icons.backspace_outlined),
                  onPressed: () => widget.controller.sendKeyTap(WinVk.backspace),
                ),
                IconButton(
                  tooltip: '回车',
                  icon: const Icon(Icons.keyboard_return),
                  onPressed: () => widget.controller.sendKeyTap(WinVk.enter),
                ),
              ],
            ),
            const SizedBox(height: 10),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: ctrl,
                    autofocus: true,
                    textInputAction: TextInputAction.send,
                    decoration: const InputDecoration(
                      hintText: '支持中文、英文、符号直接输入...',
                      border: OutlineInputBorder(),
                      isDense: true,
                    ),
                    onSubmitted: (val) {
                      if (val.isNotEmpty) {
                        widget.controller.sendTextInput(val);
                        ctrl.clear();
                      } else {
                        widget.controller.sendKeyTap(WinVk.enter);
                      }
                    },
                  ),
                ),
                const SizedBox(width: 8),
                FilledButton(
                  onPressed: () {
                    final val = ctrl.text;
                    if (val.isNotEmpty) {
                      widget.controller.sendTextInput(val);
                      ctrl.clear();
                    }
                  },
                  child: const Text('发送'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  void _showQualitySheet(MobileAppState st) {
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                '画质与帧率设置',
                style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
              ),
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
              const Text('P2P 目标帧率上限', style: TextStyle(fontSize: 13)),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                children: [15, 30, 45, 60].map((fps) {
                  return OutlinedButton(
                    onPressed: () {
                      widget.controller.setFrameRate(fps);
                      Navigator.pop(ctx);
                    },
                    child: Text('$fps FPS'),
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
        body: LayoutBuilder(
          builder: (context, constraints) {
            final viewport = Size(constraints.maxWidth, constraints.maxHeight);
            final videoRect = _computeTransformedRect(viewport, remoteW, remoteH);

            return Stack(
              children: [
                // 1. Fullscreen Interactive Remote Desktop Canvas
                Positioned.fill(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTapUp: (details) {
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
                      widget.controller.sendDoubleClick(_cursorX, _cursorY);
                    },
                    onLongPressStart: (details) {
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
                      _maxPointersInGesture = details.pointerCount;
                      _gestureMoved = false;
                      _wheelAccum = 0.0;
                      _directDragDown = false;
                    },
                    onScaleUpdate: (details) {
                      if (details.pointerCount > _maxPointersInGesture) {
                        _maxPointersInGesture = details.pointerCount;
                      }
                      final delta = details.localFocalPoint - _lastFocal;
                      _lastFocal = details.localFocalPoint;
                      if (delta.distance > 1.5) {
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
                          final nextZoom =
                              (_gestureStartZoom * details.scale).clamp(1.0, 4.5);
                          final panDelta =
                              details.localFocalPoint - _gestureStartFocal;
                          setState(() {
                            _zoom = nextZoom;
                            _pan = _clampPan(
                              _gestureStartPan + panDelta,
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
                          if (!_directDragDown && _gestureMoved) {
                            _directDragDown = true;
                            widget.controller.sendPointerButton(
                              norm.dx,
                              norm.dy,
                              button: 0,
                              pressed: true,
                            );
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
                                    '${viewer.rttMs}ms · ${viewer.fps}FPS · ${viewer.remoteWidth}×${viewer.remoteHeight} · ${st.qualityLabel}',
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
                            if (_zoom > 1.05)
                              IconButton(
                                tooltip: '重置缩放',
                                iconSize: 20,
                                color: Colors.white,
                                icon: const Icon(Icons.fit_screen),
                                onPressed: _resetZoom,
                              ),
                            IconButton(
                              tooltip: _landscapeLocked ? '解除横屏锁定' : '切换横屏',
                              iconSize: 20,
                              color: Colors.white,
                              icon: Icon(_landscapeLocked
                                  ? Icons.screen_rotation_alt
                                  : Icons.screen_lock_landscape),
                              onPressed: _toggleOrientation,
                            ),
                            IconButton(
                              tooltip: '隐藏工具栏',
                              iconSize: 20,
                              color: Colors.white70,
                              icon: const Icon(Icons.visibility_off_outlined),
                              onPressed: () =>
                                  setState(() => _hudVisible = false),
                            ),
                            IconButton(
                              tooltip: '断开远控',
                              iconSize: 20,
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
                  // Tiny floating pill to bring HUD back
                  Positioned(
                    top: 10,
                    right: 10,
                    child: SafeArea(
                      child: Material(
                        color: Colors.black.withValues(alpha: 0.55),
                        shape: const StadiumBorder(),
                        child: InkWell(
                          customBorder: const StadiumBorder(),
                          onTap: () => setState(() => _hudVisible = true),
                          child: const Padding(
                            padding: EdgeInsets.symmetric(
                              horizontal: 10,
                              vertical: 6,
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Icon(Icons.tune, color: Colors.white, size: 16),
                                SizedBox(width: 4),
                                Text(
                                  '菜单',
                                  style: TextStyle(
                                    color: Colors.white,
                                    fontSize: 12,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),

                // Remote local user priority notice banner
                if (viewer.peerLocalOwnerBusy)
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

                // 3. Bottom Control & Shortcut Toolbar
                if (_hudVisible)
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    child: SafeArea(
                      top: false,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (_shortcutBarOpen) _buildShortcutStrip(),
                          Container(
                            margin: const EdgeInsets.fromLTRB(10, 4, 10, 8),
                            padding: const EdgeInsets.symmetric(
                              horizontal: 8,
                              vertical: 6,
                            ),
                            decoration: BoxDecoration(
                              color: Colors.black.withValues(alpha: 0.72),
                              borderRadius: BorderRadius.circular(14),
                              border: Border.all(color: Colors.white12),
                            ),
                            child: SingleChildScrollView(
                              scrollDirection: Axis.horizontal,
                              child: Row(
                                children: [
                                  _toolChip(
                                    icon: _mode == _TouchControlMode.trackpad
                                        ? Icons.mouse
                                        : Icons.touch_app,
                                    label: _mode == _TouchControlMode.trackpad
                                        ? '触控板'
                                        : '直触',
                                    active: true,
                                    onTap: () {
                                      setState(() {
                                        _mode = _mode == _TouchControlMode.trackpad
                                            ? _TouchControlMode.direct
                                            : _TouchControlMode.trackpad;
                                      });
                                    },
                                  ),
                                  _toolChip(
                                    icon: Icons.pan_tool_alt_outlined,
                                    label: _dragLockActive ? '松开左键' : '拖拽锁',
                                    active: _dragLockActive,
                                    onTap: _toggleDragLock,
                                  ),
                                  _toolChip(
                                    icon: Icons.ads_click,
                                    label: '右键',
                                    onTap: () => widget.controller
                                        .sendClick(_cursorX, _cursorY, button: 1),
                                  ),
                                  _toolChip(
                                    icon: Icons.radio_button_checked,
                                    label: '中键',
                                    onTap: () => widget.controller
                                        .sendClick(_cursorX, _cursorY, button: 2),
                                  ),
                                  _toolChip(
                                    icon: Icons.keyboard_arrow_up,
                                    label: '上滚',
                                    onTap: () =>
                                        widget.controller.sendPointerWheel(120),
                                  ),
                                  _toolChip(
                                    icon: Icons.keyboard_arrow_down,
                                    label: '下滚',
                                    onTap: () =>
                                        widget.controller.sendPointerWheel(-120),
                                  ),
                                  _toolChip(
                                    icon: Icons.keyboard_alt_outlined,
                                    label: '输入',
                                    onTap: _showTextInputDialog,
                                  ),
                                  _toolChip(
                                    icon: Icons.shortcut,
                                    label: '快捷键',
                                    active: _shortcutBarOpen,
                                    onTap: () => setState(
                                        () => _shortcutBarOpen = !_shortcutBarOpen),
                                  ),
                                  _toolChip(
                                    icon: Icons.content_paste_go,
                                    label: '传剪贴板',
                                    onTap: () async {
                                      final ok = await widget.controller
                                          .pushLocalClipboardToRemote();
                                      if (context.mounted) {
                                        ScaffoldMessenger.of(context).showSnackBar(
                                          SnackBar(
                                            duration:
                                                const Duration(milliseconds: 1200),
                                            content: Text(ok
                                                ? '已推送本机剪贴板文本至远端电脑'
                                                : '本机剪贴板暂无文本'),
                                          ),
                                        );
                                      }
                                    },
                                  ),
                                  _toolChip(
                                    icon: Icons.hd_outlined,
                                    label: st.qualityLabel,
                                    onTap: () => _showQualitySheet(st),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
              ],
            );
          },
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

  Widget _buildShortcutStrip() {
    return Container(
      margin: const EdgeInsets.symmetric(horizontal: 10),
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
      decoration: BoxDecoration(
        color: Colors.black.withValues(alpha: 0.76),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: Colors.white12),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                _keyChip('Ctrl', active: _modCtrl, onTap: () => _toggleModifier('ctrl')),
                _keyChip('Alt', active: _modAlt, onTap: () => _toggleModifier('alt')),
                _keyChip('Shift', active: _modShift, onTap: () => _toggleModifier('shift')),
                _keyChip('Win', active: _modWin, onTap: () => _toggleModifier('win')),
                const SizedBox(width: 6),
                _keyChip('Esc', onTap: () => _sendKeyWithActiveModifiers(WinVk.escape)),
                _keyChip('Tab', onTap: () => _sendKeyWithActiveModifiers(WinVk.tab)),
                _keyChip('Enter', onTap: () => _sendKeyWithActiveModifiers(WinVk.enter)),
                _keyChip('BS', onTap: () => _sendKeyWithActiveModifiers(WinVk.backspace)),
                _keyChip('Del', onTap: () => _sendKeyWithActiveModifiers(WinVk.delete)),
                _keyChip('↑', onTap: () => _sendKeyWithActiveModifiers(WinVk.up)),
                _keyChip('↓', onTap: () => _sendKeyWithActiveModifiers(WinVk.down)),
                _keyChip('←', onTap: () => _sendKeyWithActiveModifiers(WinVk.left)),
                _keyChip('→', onTap: () => _sendKeyWithActiveModifiers(WinVk.right)),
              ],
            ),
          ),
          const SizedBox(height: 6),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                _keyChip('Ctrl+C', onTap: () => widget.controller.sendCombo([WinVk.control], WinVk.keyC)),
                _keyChip('Ctrl+V', onTap: () => widget.controller.sendCombo([WinVk.control], WinVk.keyV)),
                _keyChip('Ctrl+X', onTap: () => widget.controller.sendCombo([WinVk.control], WinVk.keyX)),
                _keyChip('Ctrl+Z', onTap: () => widget.controller.sendCombo([WinVk.control], WinVk.keyZ)),
                _keyChip('Ctrl+A', onTap: () => widget.controller.sendCombo([WinVk.control], WinVk.keyA)),
                _keyChip('Win+D', onTap: () => widget.controller.sendCombo([WinVk.lWin], WinVk.keyD)),
                _keyChip('Alt+Tab', onTap: () => widget.controller.sendCombo([WinVk.alt], WinVk.tab)),
                _keyChip('Alt+F4', onTap: () => widget.controller.sendCombo([WinVk.alt], WinVk.f4)),
                _keyChip('F5', onTap: () => widget.controller.sendKeyTap(WinVk.f5)),
                _keyChip(
                  'Ctrl+Alt+Del',
                  danger: true,
                  onTap: () => widget.controller.sendCtrlAltDel(),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _toolChip({
    required IconData icon,
    required String label,
    bool active = false,
    required VoidCallback onTap,
  }) {
    return Padding(
      padding: const EdgeInsets.only(right: 6),
      child: Material(
        color: active
            ? RcColors.accent.withValues(alpha: 0.90)
            : Colors.white.withValues(alpha: 0.12),
        borderRadius: BorderRadius.circular(10),
        child: InkWell(
          borderRadius: BorderRadius.circular(10),
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(icon, color: Colors.white, size: 16),
                const SizedBox(width: 5),
                Text(
                  label,
                  style: const TextStyle(color: Colors.white, fontSize: 12),
                ),
              ],
            ),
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
