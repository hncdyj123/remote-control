import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import '../ffi/rc_bindings.dart';
import '../models/app_state.dart';
import '../models/custom_shortcut.dart';

class RcController extends ChangeNotifier {
  static const MethodChannel _audioChannel =
      MethodChannel('com.rc.rc_mobile/audio');

  RcMobileBindings? _bindings;
  MobileAppState _state = const MobileAppState();
  ThemeMode _themeMode = ThemeMode.light;

  Timer? _stateTimer;
  Timer? _frameTimer;
  Timer? _audioTimer;
  bool _nativeAudioStarted = false;
  String _localDownloadDir = '';
  File? _shortcutsFile;
  List<CustomShortcut> _shortcuts = CustomShortcut.defaults();

  bool _initialized = false;
  String? _initError;

  int _lastToastSeq = 0;
  int _lastRemoteClipSeq = 0;
  int _lastFrameSeq = 0;
  bool _decodingFrame = false;
  ui.Image? _currentImage;

  String? _pendingToast;

  MobileAppState get state => _state;
  ThemeMode get themeMode => _themeMode;
  bool get initialized => _initialized;
  String? get initError => _initError;
  ui.Image? get currentImage => _currentImage;
  List<CustomShortcut> get shortcuts => List.unmodifiable(_shortcuts);

  String? consumePendingToast() {
    final msg = _pendingToast;
    _pendingToast = null;
    return msg;
  }

  void setThemeMode(ThemeMode mode) {
    if (_themeMode == mode) return;
    _themeMode = mode;
    notifyListeners();
  }

  Future<void> initialize() async {
    if (_initialized) return;
    try {
      final dir = await getApplicationSupportDirectory();
      final dataDir = Directory('${dir.path}${Platform.pathSeparator}rc-data');
      if (!dataDir.existsSync()) {
        dataDir.createSync(recursive: true);
      }
      final dlDir = Directory('${dir.path}${Platform.pathSeparator}Downloads');
      if (!dlDir.existsSync()) {
        dlDir.createSync(recursive: true);
      }
      _localDownloadDir = dlDir.path;
      _shortcutsFile = File(
        '${dataDir.path}${Platform.pathSeparator}shortcuts.json',
      );
      _shortcuts = await CustomShortcutStore.loadFromFile(_shortcutsFile!);

      final osLabel = Platform.isAndroid
          ? 'Android'
          : Platform.isIOS
              ? 'iOS'
              : Platform.operatingSystem;
      final deviceLabel = Platform.isAndroid
          ? 'Android 手机'
          : Platform.isIOS
              ? 'iPhone'
              : '移动设备';

      final bindings = RcMobileBindings.open();
      final rc = bindings.init(
        dataDir: dataDir.path,
        osName: osLabel,
        deviceName: deviceLabel,
      );
      if (rc != 0) {
        _initError = '内核初始化失败 (code=$rc)';
        notifyListeners();
        return;
      }
      _bindings = bindings;
      _initialized = true;
      await _syncLocalInterfaceIps();
      _pollState();

      _stateTimer = Timer.periodic(
        const Duration(milliseconds: 220),
        (_) => _pollState(),
      );
      _frameTimer = Timer.periodic(
        const Duration(milliseconds: 8),
        (_) => _pollFrame(),
      );
      _audioTimer = Timer.periodic(
        const Duration(milliseconds: 20),
        (_) => _pollAudio(),
      );
      notifyListeners();
    } catch (e) {
      _initError = '加载 Rust 内核动态库失败: $e';
      notifyListeners();
    }
  }

  void _pollState() {
    final b = _bindings;
    if (b == null) return;
    try {
      final raw = b.getStateJson();
      final decoded = jsonDecode(raw);
      if (decoded is! Map<String, dynamic>) return;
      final next = MobileAppState.fromJson(decoded);

      if (next.toastSeq != _lastToastSeq &&
          next.toastMessage != null &&
          next.toastMessage!.isNotEmpty) {
        _lastToastSeq = next.toastSeq;
        _pendingToast = next.toastMessage;
      }

      if (next.remoteClipboardSeq != _lastRemoteClipSeq &&
          next.remoteClipboardSeq > 0) {
        _lastRemoteClipSeq = next.remoteClipboardSeq;
        final text = b.takeRemoteClipboardText();
        if (text != null && text.isNotEmpty) {
          Clipboard.setData(ClipboardData(text: text));
        }
      }

      if (next.viewer == null && _currentImage != null) {
        _currentImage?.dispose();
        _currentImage = null;
        _lastFrameSeq = 0;
      }
      if ((next.viewer == null || !next.viewer!.audioEnabled) &&
          _nativeAudioStarted) {
        _stopNativeAudio();
      }

      _state = next;
      notifyListeners();
    } catch (_) {
      // Ignore transient parse errors during shutdown
    }
  }

  void _pollFrame() {
    final b = _bindings;
    if (b == null || _state.viewer == null || _decodingFrame) return;
    final frame = b.takeLatestFrameBorrowed(_lastFrameSeq);
    if (frame == null) return;

    _lastFrameSeq = frame.seq;
    _decodingFrame = true;
    ui.decodeImageFromPixels(
      frame.rgbaView,
      frame.width,
      frame.height,
      ui.PixelFormat.rgba8888,
      (ui.Image img) {
        frame.dispose();
        final prev = _currentImage;
        _currentImage = img;
        _decodingFrame = false;
        notifyListeners();
        // Dispose old GPU texture after scheduling repaint
        WidgetsBinding.instance.addPostFrameCallback((_) {
          prev?.dispose();
        });
      },
    );
  }

  void _pollAudio() {
    final b = _bindings;
    final viewer = _state.viewer;
    if (b == null || viewer == null || !viewer.audioEnabled) return;
    if (!_nativeAudioStarted) {
      _nativeAudioStarted = true;
      _audioChannel.invokeMethod<void>('start', {'sampleRate': 24000}).catchError(
        (_) {},
      );
    }
    for (var i = 0; i < 3; i++) {
      final pcm = b.takeAudioPcmBytes();
      if (pcm == null || pcm.isEmpty) break;
      _audioChannel.invokeMethod<void>('write', {'pcm': pcm}).catchError((_) {});
    }
  }

  void _stopNativeAudio() {
    if (!_nativeAudioStarted) return;
    _nativeAudioStarted = false;
    _audioChannel.invokeMethod<void>('stop').catchError((_) {});
  }

  String get localDownloadDir => _localDownloadDir;

  // ---- Account & Settings ----
  void login({
    required String serverHost,
    required int httpPort,
    required String username,
    required String password,
  }) {
    _bindings?.login(
      serverHost: serverHost,
      httpPort: httpPort,
      username: username,
      password: password,
    );
    _pollState();
  }

  void logout() {
    _bindings?.logout();
    _pollState();
  }

  void updateNetworkConfig({
    String serverHost = '',
    int httpPort = 0,
    bool? forceRelay,
    int? qualityPreset,
  }) {
    _bindings?.updateNetworkConfig(
      serverHost: serverHost,
      httpPort: httpPort,
      forceRelay: forceRelay == null ? -1 : (forceRelay ? 1 : 0),
      qualityPreset: qualityPreset ?? -1,
    );
    _pollState();
  }

  void refreshDevices() {
    _bindings?.refreshDevices();
    _pollState();
  }

  void updateDeviceRemark(String deviceId, String remark) {
    _bindings?.updateDeviceRemark(deviceId, remark);
    _pollState();
  }

  void unbindDevice(String deviceId) {
    _bindings?.unbindDevice(deviceId);
    _pollState();
  }

  void removeSavedDevice(String deviceId) {
    _bindings?.removeSavedDevice(deviceId);
    _pollState();
  }

  void clearHistory() {
    _bindings?.clearHistory();
    _pollState();
  }

  Future<void> _syncLocalInterfaceIps() async {
    final b = _bindings;
    if (b == null) return;
    try {
      final ifaces = await NetworkInterface.list(
        includeLoopback: false,
        includeLinkLocal: false,
      );
      final ips = <String>[];
      for (final iface in ifaces) {
        final name = iface.name.toLowerCase();
        final isVirtual = name.contains('tun') ||
            name.contains('tap') ||
            name.contains('utun') ||
            name.contains('wg') ||
            name.contains('ppp');
        for (final addr in iface.addresses) {
          final raw = addr.address.split('%').first.trim();
          if (raw.isEmpty || ips.contains(raw)) continue;
          if (isVirtual) {
            ips.add(raw);
          } else {
            ips.insert(0, raw);
          }
        }
      }
      if (ips.isNotEmpty) {
        b.setLocalIps(ips.join(','));
      }
    } catch (_) {
      // Ignore platform NIC query errors; Rust core retains route-probing fallback
    }
  }

  // ---- Remote Control Session ----
  void connect(String targetId, String rawCode) {
    _syncLocalInterfaceIps().whenComplete(() {
      _bindings?.connect(targetId, rawCode);
      _pollState();
    });
  }

  void disconnect() {
    _bindings?.disconnect();
    _pollState();
  }

  void sendPointerMove(double normX, double normY) {
    _bindings?.sendPointerMove(normX, normY);
  }

  void sendPointerButton(
    double normX,
    double normY, {
    required int button,
    required bool pressed,
  }) {
    _bindings?.sendPointerButton(normX, normY, button: button, pressed: pressed);
  }

  void sendClick(double normX, double normY, {int button = 0}) {
    final b = _bindings;
    if (b == null) return;
    b.sendPointerButton(normX, normY, button: button, pressed: true);
    b.sendPointerButton(normX, normY, button: button, pressed: false);
  }

  void sendDoubleClick(double normX, double normY) {
    sendClick(normX, normY, button: 0);
    Future<void>.delayed(const Duration(milliseconds: 55), () {
      sendClick(normX, normY, button: 0);
    });
  }

  void sendPointerWheel(int deltaY) {
    _bindings?.sendPointerWheel(deltaY);
  }

  void sendKeyAction(int vkCode, bool pressed) {
    _bindings?.sendKeyAction(vkCode, pressed);
  }

  void sendKeyTap(int vkCode) {
    final b = _bindings;
    if (b == null) return;
    b.sendKeyAction(vkCode, true);
    b.sendKeyAction(vkCode, false);
  }

  void sendCombo(List<int> modifiers, int keyVk) {
    final b = _bindings;
    if (b == null) return;
    for (final m in modifiers) {
      b.sendKeyAction(m, true);
    }
    b.sendKeyAction(keyVk, true);
    b.sendKeyAction(keyVk, false);
    for (final m in modifiers.reversed) {
      b.sendKeyAction(m, false);
    }
  }

  void sendTextInput(String text) {
    if (text.isEmpty) return;
    _bindings?.sendTextInput(text);
  }

  void sendCtrlAltDel() {
    _bindings?.sendCtrlAltDel();
  }

  void sendLockScreen() {
    _bindings?.sendLockScreen();
  }

  // ---- Custom Shortcuts & Macros ----
  void _persistShortcuts() {
    final f = _shortcutsFile;
    if (f == null) return;
    CustomShortcutStore.saveToFile(f, _shortcuts);
  }

  void addShortcut(CustomShortcut shortcut) {
    _shortcuts = [shortcut, ..._shortcuts];
    _persistShortcuts();
    notifyListeners();
  }

  void updateShortcut(CustomShortcut updated) {
    final idx = _shortcuts.indexWhere((s) => s.id == updated.id);
    if (idx < 0) return;
    final next = List<CustomShortcut>.from(_shortcuts);
    next[idx] = updated;
    _shortcuts = next;
    _persistShortcuts();
    notifyListeners();
  }

  void deleteShortcut(String id) {
    _shortcuts = _shortcuts.where((s) => s.id != id).toList();
    _persistShortcuts();
    notifyListeners();
  }

  void reorderShortcut(int oldIndex, int newIndex) {
    if (oldIndex < 0 || oldIndex >= _shortcuts.length) return;
    var target = newIndex;
    if (target > oldIndex) target -= 1;
    if (target < 0 || target >= _shortcuts.length || target == oldIndex) return;
    final next = List<CustomShortcut>.from(_shortcuts);
    final item = next.removeAt(oldIndex);
    next.insert(target, item);
    _shortcuts = next;
    _persistShortcuts();
    notifyListeners();
  }

  void resetShortcutsToDefaults() {
    _shortcuts = CustomShortcut.defaults();
    _persistShortcuts();
    notifyListeners();
  }

  Future<void> triggerShortcut(CustomShortcut shortcut) async {
    if (shortcut.special == 'CAD') {
      sendCtrlAltDel();
      return;
    }
    if (shortcut.steps.length == 1) {
      final only = shortcut.steps.first;
      if (only.mods.length == 1 &&
          only.mods.first == 'Win' &&
          only.key.toUpperCase() == 'L') {
        sendLockScreen();
        return;
      }
    }
    for (var i = 0; i < shortcut.steps.length; i++) {
      final step = shortcut.steps[i];
      final modVks = step.modifierVks;
      final mainVk = step.keyVk;
      if (mainVk != null) {
        if (modVks.isEmpty) {
          sendKeyTap(mainVk);
        } else {
          sendCombo(modVks, mainVk);
        }
      } else if (modVks.isNotEmpty) {
        if (modVks.length == 1) {
          sendKeyTap(modVks.first);
        } else {
          sendCombo(modVks.sublist(0, modVks.length - 1), modVks.last);
        }
      }
      if (i + 1 < shortcut.steps.length) {
        await Future<void>.delayed(const Duration(milliseconds: 45));
      }
    }
  }

  void setQuality(int presetIdx) {
    _bindings?.setQuality(presetIdx);
    _pollState();
  }

  void setFrameRate(int maxFps) {
    _bindings?.setFrameRate(maxFps);
  }

  void setCursorOverlay(bool showDot) {
    _bindings?.setCursorOverlay(showDot);
  }

  void setMonitor(int monitorIndex) {
    _bindings?.setMonitor(monitorIndex);
    _pollState();
  }

  void setAudioEnabled(bool enabled) {
    _bindings?.setAudioEnabled(enabled);
    if (!enabled) {
      _stopNativeAudio();
    }
    _pollState();
  }

  void setVideoCodec(bool preferH264) {
    _bindings?.setVideoCodec(preferH264);
    _pollState();
  }

  void fileListRemote(String path) {
    _bindings?.fileListRemote(path);
    _pollState();
  }

  void fileDownload(String remotePath, {String? localDir}) {
    final dir = (localDir != null && localDir.isNotEmpty)
        ? localDir
        : _localDownloadDir;
    if (dir.isEmpty) return;
    _bindings?.fileDownload(remotePath, dir);
    _pollState();
  }

  void fileUpload(String localPath, String remoteDir) {
    _bindings?.fileUpload(localPath, remoteDir);
    _pollState();
  }

  void fileCancel(int transferId) {
    _bindings?.fileCancel(transferId);
    _pollState();
  }

  Future<bool> pushLocalClipboardToRemote() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text ?? '';
    if (text.isEmpty) return false;
    _bindings?.pushClipboardText(text);
    return true;
  }

  @override
  void dispose() {
    _stateTimer?.cancel();
    _frameTimer?.cancel();
    _audioTimer?.cancel();
    _stopNativeAudio();
    _currentImage?.dispose();
    super.dispose();
  }
}
