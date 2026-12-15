import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

final class RcFrameHandle extends Struct {
  @Uint32()
  external int seq;

  @Uint32()
  external int width;

  @Uint32()
  external int height;

  @Size()
  external int dataLen;

  external Pointer<Uint8> dataPtr;

  @Size()
  external int capacity;
}

class BorrowedVideoFrame {
  final int seq;
  final int width;
  final int height;
  final Uint8List rgbaView;
  final void Function() _onDispose;
  bool _disposed = false;

  BorrowedVideoFrame({
    required this.seq,
    required this.width,
    required this.height,
    required this.rgbaView,
    required void Function() onDispose,
  }) : _onDispose = onDispose;

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _onDispose();
  }
}

typedef _InitNative = Int32 Function(
    Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>);
typedef _InitDart = int Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>);

typedef _FreeStringNative = Void Function(Pointer<Utf8>);
typedef _FreeStringDart = void Function(Pointer<Utf8>);

typedef _GetStringNative = Pointer<Utf8> Function();
typedef _GetStringDart = Pointer<Utf8> Function();

typedef _LoginNative = Int32 Function(
    Pointer<Utf8>, Uint16, Uint16, Pointer<Utf8>, Pointer<Utf8>);
typedef _LoginDart = int Function(
    Pointer<Utf8>, int, int, Pointer<Utf8>, Pointer<Utf8>);

typedef _NoArgIntNative = Int32 Function();
typedef _NoArgIntDart = int Function();

typedef _UpdateNetNative = Int32 Function(
    Pointer<Utf8>, Uint16, Int32, Int32);
typedef _UpdateNetDart = int Function(Pointer<Utf8>, int, int, int);

typedef _TwoStrIntNative = Int32 Function(Pointer<Utf8>, Pointer<Utf8>);
typedef _TwoStrIntDart = int Function(Pointer<Utf8>, Pointer<Utf8>);

typedef _OneStrIntNative = Int32 Function(Pointer<Utf8>);
typedef _OneStrIntDart = int Function(Pointer<Utf8>);

typedef _PointerMoveNative = Int32 Function(Float, Float);
typedef _PointerMoveDart = int Function(double, double);

typedef _PointerButtonNative = Int32 Function(Float, Float, Uint8, Int32);
typedef _PointerButtonDart = int Function(double, double, int, int);

typedef _PointerWheelNative = Int32 Function(Int32);
typedef _PointerWheelDart = int Function(int);

typedef _KeyActionNative = Int32 Function(Uint16, Int32);
typedef _KeyActionDart = int Function(int, int);

typedef _Uint8IntNative = Int32 Function(Uint8);
typedef _Uint8IntDart = int Function(int);

typedef _Int32IntNative = Int32 Function(Int32);
typedef _Int32IntDart = int Function(int);

typedef _Uint32IntNative = Int32 Function(Uint32);
typedef _Uint32IntDart = int Function(int);

typedef _TakeAudioNative = Int32 Function(Pointer<Int16>, Size);
typedef _TakeAudioDart = int Function(Pointer<Int16>, int);

typedef _TakeFrameNative = Int32 Function(Uint32, Pointer<RcFrameHandle>);
typedef _TakeFrameDart = int Function(int, Pointer<RcFrameHandle>);

typedef _FreeFrameNative = Void Function(Pointer<RcFrameHandle>);
typedef _FreeFrameDart = void Function(Pointer<RcFrameHandle>);

class RcMobileBindings {
  RcMobileBindings._(DynamicLibrary lib)
      : _init = lib.lookupFunction<_InitNative, _InitDart>('rc_mobile_init'),
        _freeString = lib.lookupFunction<_FreeStringNative, _FreeStringDart>(
            'rc_mobile_free_string'),
        _getStateJson = lib.lookupFunction<_GetStringNative, _GetStringDart>(
            'rc_mobile_get_state_json'),
        _login =
            lib.lookupFunction<_LoginNative, _LoginDart>('rc_mobile_login'),
        _logout = lib
            .lookupFunction<_NoArgIntNative, _NoArgIntDart>('rc_mobile_logout'),
        _updateNetworkConfig =
            lib.lookupFunction<_UpdateNetNative, _UpdateNetDart>(
                'rc_mobile_update_network_config'),
        _refreshDevices = lib.lookupFunction<_NoArgIntNative, _NoArgIntDart>(
            'rc_mobile_refresh_devices'),
        _updateDeviceRemark =
            lib.lookupFunction<_TwoStrIntNative, _TwoStrIntDart>(
                'rc_mobile_update_device_remark'),
        _unbindDevice = lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
            'rc_mobile_unbind_device'),
        _removeSavedDevice =
            lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
                'rc_mobile_remove_saved_device'),
        _clearHistory = lib.lookupFunction<_NoArgIntNative, _NoArgIntDart>(
            'rc_mobile_clear_history'),
        _connect = lib
            .lookupFunction<_TwoStrIntNative, _TwoStrIntDart>('rc_mobile_connect'),
        _disconnect = lib.lookupFunction<_NoArgIntNative, _NoArgIntDart>(
            'rc_mobile_disconnect'),
        _sendPointerMove =
            lib.lookupFunction<_PointerMoveNative, _PointerMoveDart>(
                'rc_mobile_send_pointer_move'),
        _sendPointerButton =
            lib.lookupFunction<_PointerButtonNative, _PointerButtonDart>(
                'rc_mobile_send_pointer_button'),
        _sendPointerWheel =
            lib.lookupFunction<_PointerWheelNative, _PointerWheelDart>(
                'rc_mobile_send_pointer_wheel'),
        _sendKeyAction = lib.lookupFunction<_KeyActionNative, _KeyActionDart>(
            'rc_mobile_send_key_action'),
        _sendTextInput = lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
            'rc_mobile_send_text_input'),
        _sendCtrlAltDel = lib.lookupFunction<_NoArgIntNative, _NoArgIntDart>(
            'rc_mobile_send_ctrl_alt_del'),
        _sendLockScreen = lib.lookupFunction<_NoArgIntNative, _NoArgIntDart>(
            'rc_mobile_send_lock_screen'),
        _setQuality = lib.lookupFunction<_Uint8IntNative, _Uint8IntDart>(
            'rc_mobile_set_quality'),
        _setLocalIps = lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
            'rc_mobile_set_local_ips'),
        _setFrameRate = lib.lookupFunction<_Uint8IntNative, _Uint8IntDart>(
            'rc_mobile_set_frame_rate'),
        _setCursorOverlay = lib.lookupFunction<_Int32IntNative, _Int32IntDart>(
            'rc_mobile_set_cursor_overlay'),
        _setMonitor = lib.lookupFunction<_Int32IntNative, _Int32IntDart>(
            'rc_mobile_set_monitor'),
        _setAudioEnabled = lib.lookupFunction<_Int32IntNative, _Int32IntDart>(
            'rc_mobile_set_audio_enabled'),
        _takeAudioPcm = lib.lookupFunction<_TakeAudioNative, _TakeAudioDart>(
            'rc_mobile_take_audio_pcm'),
        _setVideoCodec = lib.lookupFunction<_Int32IntNative, _Int32IntDart>(
            'rc_mobile_set_video_codec'),
        _fileListRemote = lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
            'rc_mobile_file_list_remote'),
        _fileDownload = lib.lookupFunction<_TwoStrIntNative, _TwoStrIntDart>(
            'rc_mobile_file_download'),
        _fileUpload = lib.lookupFunction<_TwoStrIntNative, _TwoStrIntDart>(
            'rc_mobile_file_upload'),
        _fileCancel = lib.lookupFunction<_Uint32IntNative, _Uint32IntDart>(
            'rc_mobile_file_cancel'),
        _pushClipboardText =
            lib.lookupFunction<_OneStrIntNative, _OneStrIntDart>(
                'rc_mobile_push_clipboard_text'),
        _takeRemoteClipboardText =
            lib.lookupFunction<_GetStringNative, _GetStringDart>(
                'rc_mobile_take_remote_clipboard_text'),
        _takeLatestFrame = lib.lookupFunction<_TakeFrameNative, _TakeFrameDart>(
            'rc_mobile_take_latest_frame'),
        _freeFrame = lib.lookupFunction<_FreeFrameNative, _FreeFrameDart>(
            'rc_mobile_free_frame');

  factory RcMobileBindings.open() {
    final DynamicLibrary lib;
    if (Platform.isAndroid) {
      lib = DynamicLibrary.open('librc_mobile_ffi.so');
    } else if (Platform.isIOS) {
      lib = DynamicLibrary.process();
    } else if (Platform.isWindows) {
      lib = DynamicLibrary.open('rc_mobile_ffi.dll');
    } else if (Platform.isMacOS) {
      lib = DynamicLibrary.open('librc_mobile_ffi.dylib');
    } else {
      lib = DynamicLibrary.open('librc_mobile_ffi.so');
    }
    return RcMobileBindings._(lib);
  }

  final _InitDart _init;
  final _FreeStringDart _freeString;
  final _GetStringDart _getStateJson;
  final _LoginDart _login;
  final _NoArgIntDart _logout;
  final _UpdateNetDart _updateNetworkConfig;
  final _NoArgIntDart _refreshDevices;
  final _TwoStrIntDart _updateDeviceRemark;
  final _OneStrIntDart _unbindDevice;
  final _OneStrIntDart _removeSavedDevice;
  final _NoArgIntDart _clearHistory;
  final _TwoStrIntDart _connect;
  final _NoArgIntDart _disconnect;
  final _PointerMoveDart _sendPointerMove;
  final _PointerButtonDart _sendPointerButton;
  final _PointerWheelDart _sendPointerWheel;
  final _KeyActionDart _sendKeyAction;
  final _OneStrIntDart _sendTextInput;
  final _NoArgIntDart _sendCtrlAltDel;
  final _NoArgIntDart _sendLockScreen;
  final _Uint8IntDart _setQuality;
  final _OneStrIntDart _setLocalIps;
  final _Uint8IntDart _setFrameRate;
  final _Int32IntDart _setCursorOverlay;
  final _Int32IntDart _setMonitor;
  final _Int32IntDart _setAudioEnabled;
  final _TakeAudioDart _takeAudioPcm;
  final _Int32IntDart _setVideoCodec;
  final _OneStrIntDart _fileListRemote;
  final _TwoStrIntDart _fileDownload;
  final _TwoStrIntDart _fileUpload;
  final _Uint32IntDart _fileCancel;
  final _OneStrIntDart _pushClipboardText;
  final _GetStringDart _takeRemoteClipboardText;
  final _TakeFrameDart _takeLatestFrame;
  final _FreeFrameDart _freeFrame;

  int init({
    required String dataDir,
    required String osName,
    required String deviceName,
  }) {
    final pDir = dataDir.toNativeUtf8();
    final pOs = osName.toNativeUtf8();
    final pName = deviceName.toNativeUtf8();
    try {
      return _init(pDir, pOs, pName);
    } finally {
      malloc.free(pDir);
      malloc.free(pOs);
      malloc.free(pName);
    }
  }

  String getStateJson() {
    final ptr = _getStateJson();
    if (ptr == nullptr) return '{}';
    try {
      return ptr.toDartString();
    } finally {
      _freeString(ptr);
    }
  }

  int login({
    required String serverHost,
    required int httpPort,
    int signalPort = 21116,
    required String username,
    required String password,
  }) {
    final pHost = serverHost.toNativeUtf8();
    final pUser = username.toNativeUtf8();
    final pPass = password.toNativeUtf8();
    try {
      return _login(pHost, httpPort, signalPort, pUser, pPass);
    } finally {
      malloc.free(pHost);
      malloc.free(pUser);
      malloc.free(pPass);
    }
  }

  int logout() => _logout();

  int updateNetworkConfig({
    String serverHost = '',
    int httpPort = 0,
    int forceRelay = -1,
    int qualityPreset = -1,
  }) {
    final pHost = serverHost.toNativeUtf8();
    try {
      return _updateNetworkConfig(pHost, httpPort, forceRelay, qualityPreset);
    } finally {
      malloc.free(pHost);
    }
  }

  int refreshDevices() => _refreshDevices();

  int updateDeviceRemark(String deviceId, String remark) {
    final pId = deviceId.toNativeUtf8();
    final pRemark = remark.toNativeUtf8();
    try {
      return _updateDeviceRemark(pId, pRemark);
    } finally {
      malloc.free(pId);
      malloc.free(pRemark);
    }
  }

  int unbindDevice(String deviceId) {
    final pId = deviceId.toNativeUtf8();
    try {
      return _unbindDevice(pId);
    } finally {
      malloc.free(pId);
    }
  }

  int removeSavedDevice(String deviceId) {
    final pId = deviceId.toNativeUtf8();
    try {
      return _removeSavedDevice(pId);
    } finally {
      malloc.free(pId);
    }
  }

  int clearHistory() => _clearHistory();

  int connect(String targetId, String rawCode) {
    final pId = targetId.toNativeUtf8();
    final pCode = rawCode.toNativeUtf8();
    try {
      return _connect(pId, pCode);
    } finally {
      malloc.free(pId);
      malloc.free(pCode);
    }
  }

  int disconnect() => _disconnect();

  int sendPointerMove(double normX, double normY) =>
      _sendPointerMove(normX, normY);

  int sendPointerButton(
    double normX,
    double normY, {
    required int button,
    required bool pressed,
  }) =>
      _sendPointerButton(normX, normY, button, pressed ? 1 : 0);

  int sendPointerWheel(int deltaY) => _sendPointerWheel(deltaY);

  int sendKeyAction(int vkCode, bool pressed) =>
      _sendKeyAction(vkCode, pressed ? 1 : 0);

  int sendTextInput(String text) {
    final pText = text.toNativeUtf8();
    try {
      return _sendTextInput(pText);
    } finally {
      malloc.free(pText);
    }
  }

  int sendCtrlAltDel() => _sendCtrlAltDel();

  int sendLockScreen() => _sendLockScreen();

  int setQuality(int presetIdx) => _setQuality(presetIdx);

  int setLocalIps(String ipsCsv) {
    final p = ipsCsv.toNativeUtf8();
    try {
      return _setLocalIps(p);
    } finally {
      malloc.free(p);
    }
  }

  int setFrameRate(int maxFps) => _setFrameRate(maxFps);

  int setCursorOverlay(bool showDot) => _setCursorOverlay(showDot ? 1 : 0);

  int setMonitor(int monitorIndex) => _setMonitor(monitorIndex);

  int setAudioEnabled(bool enabled) => _setAudioEnabled(enabled ? 1 : 0);

  Uint8List? takeAudioPcmBytes({int maxSamples = 2048}) {
    final buf = calloc<Int16>(maxSamples);
    try {
      final n = _takeAudioPcm(buf, maxSamples);
      if (n <= 0) return null;
      return Uint8List.fromList(buf.cast<Uint8>().asTypedList(n * 2));
    } finally {
      calloc.free(buf);
    }
  }

  int setVideoCodec(bool preferH264) => _setVideoCodec(preferH264 ? 1 : 0);

  int fileListRemote(String path) {
    final p = path.toNativeUtf8();
    try {
      return _fileListRemote(p);
    } finally {
      malloc.free(p);
    }
  }

  int fileDownload(String remotePath, String localDir) {
    final pR = remotePath.toNativeUtf8();
    final pL = localDir.toNativeUtf8();
    try {
      return _fileDownload(pR, pL);
    } finally {
      malloc.free(pR);
      malloc.free(pL);
    }
  }

  int fileUpload(String localPath, String remoteDir) {
    final pL = localPath.toNativeUtf8();
    final pR = remoteDir.toNativeUtf8();
    try {
      return _fileUpload(pL, pR);
    } finally {
      malloc.free(pL);
      malloc.free(pR);
    }
  }

  int fileCancel(int transferId) => _fileCancel(transferId);

  int pushClipboardText(String text) {
    final pText = text.toNativeUtf8();
    try {
      return _pushClipboardText(pText);
    } finally {
      malloc.free(pText);
    }
  }

  String? takeRemoteClipboardText() {
    final ptr = _takeRemoteClipboardText();
    if (ptr == nullptr) return null;
    try {
      return ptr.toDartString();
    } finally {
      _freeString(ptr);
    }
  }

  /// Zero-copy FFI frame borrow: exposes Rust RGBA buffer directly as a typed view
  /// without allocating an intermediate 8 MB Dart Uint8List copy.
  /// Caller MUST call `frame.dispose()` once GPU upload finishes.
  BorrowedVideoFrame? takeLatestFrameBorrowed(int lastSeenSeq) {
    final handlePtr = calloc<RcFrameHandle>();
    final res = _takeLatestFrame(lastSeenSeq, handlePtr);
    if (res != 1) {
      calloc.free(handlePtr);
      return null;
    }
    final ref = handlePtr.ref;
    if (ref.dataPtr == nullptr || ref.dataLen <= 0) {
      _freeFrame(handlePtr);
      calloc.free(handlePtr);
      return null;
    }
    final view = ref.dataPtr.asTypedList(ref.dataLen);
    return BorrowedVideoFrame(
      seq: ref.seq,
      width: ref.width,
      height: ref.height,
      rgbaView: view,
      onDispose: () {
        _freeFrame(handlePtr);
        calloc.free(handlePtr);
      },
    );
  }
}
