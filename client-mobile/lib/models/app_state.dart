class SavedDeviceModel {
  final String deviceId;
  final String alias;
  final String remark;
  final String savedCode;
  final String lastConnectedAt;

  const SavedDeviceModel({
    required this.deviceId,
    required this.alias,
    required this.remark,
    required this.savedCode,
    required this.lastConnectedAt,
  });

  factory SavedDeviceModel.fromJson(Map<String, dynamic> json) {
    return SavedDeviceModel(
      deviceId: (json['deviceId'] ?? '').toString(),
      alias: (json['alias'] ?? '').toString(),
      remark: (json['remark'] ?? '').toString(),
      savedCode: (json['savedCode'] ?? '').toString(),
      lastConnectedAt: (json['lastConnectedAt'] ?? '').toString(),
    );
  }
}

class AccountDeviceModel {
  final String deviceId;
  final String deviceName;
  final String osName;
  final String ownerUsername;
  final bool online;
  final bool enabled;
  final int lastSeenMs;
  final String remark;

  const AccountDeviceModel({
    required this.deviceId,
    required this.deviceName,
    required this.osName,
    required this.ownerUsername,
    required this.online,
    required this.enabled,
    required this.lastSeenMs,
    required this.remark,
  });

  factory AccountDeviceModel.fromJson(Map<String, dynamic> json) {
    return AccountDeviceModel(
      deviceId: (json['deviceId'] ?? '').toString(),
      deviceName: (json['deviceName'] ?? '').toString(),
      osName: (json['osName'] ?? '').toString(),
      ownerUsername: (json['ownerUsername'] ?? '').toString(),
      online: json['online'] == true,
      enabled: json['enabled'] != false,
      lastSeenMs: (json['lastSeenMs'] as num?)?.toInt() ?? 0,
      remark: (json['remark'] ?? '').toString(),
    );
  }

  String get displayName {
    if (remark.trim().isNotEmpty) return remark.trim();
    if (deviceName.trim().isNotEmpty) return deviceName.trim();
    return formatDeviceId(deviceId);
  }
}

class ControlRecordModel {
  final String id;
  final String direction;
  final String peerDeviceId;
  final String peerDeviceName;
  final String transportMode;
  final String authType;
  final String startedAt;
  final String endedAt;
  final int durationSec;
  final String resultNote;

  const ControlRecordModel({
    required this.id,
    required this.direction,
    required this.peerDeviceId,
    required this.peerDeviceName,
    required this.transportMode,
    required this.authType,
    required this.startedAt,
    required this.endedAt,
    required this.durationSec,
    required this.resultNote,
  });

  factory ControlRecordModel.fromJson(Map<String, dynamic> json) {
    return ControlRecordModel(
      id: (json['id'] ?? '').toString(),
      direction: (json['direction'] ?? '').toString(),
      peerDeviceId: (json['peerDeviceId'] ?? '').toString(),
      peerDeviceName: (json['peerDeviceName'] ?? '').toString(),
      transportMode: (json['transportMode'] ?? '').toString(),
      authType: (json['authType'] ?? '').toString(),
      startedAt: (json['startedAt'] ?? '').toString(),
      endedAt: (json['endedAt'] ?? '').toString(),
      durationSec: (json['durationSec'] as num?)?.toInt() ?? 0,
      resultNote: (json['resultNote'] ?? '').toString(),
    );
  }
}

class MonitorInfoModel {
  final int index;
  final String name;
  final int left;
  final int top;
  final int width;
  final int height;
  final bool isPrimary;

  const MonitorInfoModel({
    required this.index,
    required this.name,
    required this.left,
    required this.top,
    required this.width,
    required this.height,
    required this.isPrimary,
  });

  factory MonitorInfoModel.fromJson(Map<String, dynamic> json) {
    return MonitorInfoModel(
      index: (json['index'] as num?)?.toInt() ?? 0,
      name: (json['name'] ?? '显示器').toString(),
      left: (json['left'] as num?)?.toInt() ?? 0,
      top: (json['top'] as num?)?.toInt() ?? 0,
      width: (json['width'] as num?)?.toInt() ?? 1920,
      height: (json['height'] as num?)?.toInt() ?? 1080,
      isPrimary: json['isPrimary'] == true,
    );
  }
}

class RemoteFileEntryModel {
  final String name;
  final String path;
  final bool isDir;
  final int size;
  final int modifiedMs;

  const RemoteFileEntryModel({
    required this.name,
    required this.path,
    required this.isDir,
    required this.size,
    required this.modifiedMs,
  });

  factory RemoteFileEntryModel.fromJson(Map<String, dynamic> json) {
    return RemoteFileEntryModel(
      name: (json['name'] ?? '').toString(),
      path: (json['path'] ?? '').toString(),
      isDir: json['is_dir'] == true || json['isDir'] == true,
      size: (json['size'] as num?)?.toInt() ?? 0,
      modifiedMs: (json['modified_ms'] as num?)?.toInt() ??
          (json['modifiedMs'] as num?)?.toInt() ??
          0,
    );
  }
}

class FileTransferItemModel {
  final int transferId;
  final String direction;
  final String fileName;
  final int totalBytes;
  final int transferredBytes;
  final String status;
  final String? errorMessage;

  const FileTransferItemModel({
    required this.transferId,
    required this.direction,
    required this.fileName,
    required this.totalBytes,
    required this.transferredBytes,
    required this.status,
    this.errorMessage,
  });

  double get progress {
    if (totalBytes <= 0) return status == 'completed' ? 1.0 : 0.0;
    return (transferredBytes / totalBytes).clamp(0.0, 1.0);
  }

  factory FileTransferItemModel.fromJson(Map<String, dynamic> json) {
    return FileTransferItemModel(
      transferId: (json['transferId'] as num?)?.toInt() ?? 0,
      direction: (json['direction'] ?? 'download').toString(),
      fileName: (json['fileName'] ?? '').toString(),
      totalBytes: (json['totalBytes'] as num?)?.toInt() ?? 0,
      transferredBytes: (json['transferredBytes'] as num?)?.toInt() ?? 0,
      status: (json['status'] ?? 'in_progress').toString(),
      errorMessage: json['errorMessage']?.toString(),
    );
  }
}

class ViewerSessionModel {
  final String peerId;
  final String peerIdFormatted;
  final String peerName;
  final String linkMode;
  final String linkModeLabel;
  final int rttMs;
  final int fps;
  final int remoteWidth;
  final int remoteHeight;
  final bool peerLocalOwnerBusy;
  final String statusText;
  final int latestFrameSeq;
  final bool clipboardSyncEnabled;
  final List<MonitorInfoModel> monitors;
  final int activeMonitor;
  final bool audioEnabled;
  final String captureBackend;
  final String codecName;
  final int bitrateKbps;
  final bool preferH264;
  final bool reconnecting;
  final int reconnectAttempt;
  final int reconnectMaxAttempts;
  final String remotePath;
  final List<RemoteFileEntryModel> remoteEntries;
  final bool remoteLoading;
  final String? remoteError;
  final List<FileTransferItemModel> transfers;
  final String p2pDiag;

  const ViewerSessionModel({
    required this.peerId,
    required this.peerIdFormatted,
    required this.peerName,
    required this.linkMode,
    required this.linkModeLabel,
    required this.rttMs,
    required this.fps,
    required this.remoteWidth,
    required this.remoteHeight,
    required this.peerLocalOwnerBusy,
    required this.statusText,
    required this.latestFrameSeq,
    required this.clipboardSyncEnabled,
    this.monitors = const [],
    this.activeMonitor = 0,
    this.audioEnabled = false,
    this.captureBackend = 'DXGI',
    this.codecName = 'Tile-JPEG',
    this.bitrateKbps = 0,
    this.preferH264 = false,
    this.reconnecting = false,
    this.reconnectAttempt = 0,
    this.reconnectMaxAttempts = 5,
    this.remotePath = '',
    this.remoteEntries = const [],
    this.remoteLoading = false,
    this.remoteError,
    this.transfers = const [],
    this.p2pDiag = '',
  });

  factory ViewerSessionModel.fromJson(Map<String, dynamic> json) {
    return ViewerSessionModel(
      peerId: (json['peerId'] ?? '').toString(),
      peerIdFormatted: (json['peerIdFormatted'] ?? '').toString(),
      peerName: (json['peerName'] ?? '').toString(),
      linkMode: (json['linkMode'] ?? 'negotiating').toString(),
      linkModeLabel: (json['linkModeLabel'] ?? '').toString(),
      rttMs: (json['rttMs'] as num?)?.toInt() ?? 0,
      fps: (json['fps'] as num?)?.toInt() ?? 0,
      remoteWidth: (json['remoteWidth'] as num?)?.toInt() ?? 1280,
      remoteHeight: (json['remoteHeight'] as num?)?.toInt() ?? 720,
      peerLocalOwnerBusy: json['peerLocalOwnerBusy'] == true,
      statusText: (json['statusText'] ?? '').toString(),
      latestFrameSeq: (json['latestFrameSeq'] as num?)?.toInt() ?? 0,
      clipboardSyncEnabled: json['clipboardSyncEnabled'] != false,
      monitors: (json['monitors'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(MonitorInfoModel.fromJson)
          .toList(),
      activeMonitor: (json['activeMonitor'] as num?)?.toInt() ?? 0,
      audioEnabled: json['audioEnabled'] == true,
      captureBackend: (json['captureBackend'] ?? 'DXGI').toString(),
      codecName: (json['codecName'] ?? 'Tile-JPEG').toString(),
      bitrateKbps: (json['bitrateKbps'] as num?)?.toInt() ?? 0,
      preferH264: json['preferH264'] == true,
      reconnecting: json['reconnecting'] == true,
      reconnectAttempt: (json['reconnectAttempt'] as num?)?.toInt() ?? 0,
      reconnectMaxAttempts: (json['reconnectMaxAttempts'] as num?)?.toInt() ?? 5,
      remotePath: (json['remotePath'] ?? '').toString(),
      remoteEntries: (json['remoteEntries'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(RemoteFileEntryModel.fromJson)
          .toList(),
      remoteLoading: json['remoteLoading'] == true,
      remoteError: json['remoteError']?.toString(),
      transfers: (json['transfers'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(FileTransferItemModel.fromJson)
          .toList(),
      p2pDiag: (json['p2pDiag'] ?? '').toString(),
    );
  }
}

class MobileAppState {
  final String deviceId;
  final String deviceIdFormatted;
  final String deviceName;
  final String serverHost;
  final int httpPort;
  final int signalPort;
  final int relayPort;
  final bool forceRelay;
  final int p2pTimeoutMs;
  final int qualityPreset;
  final String qualityLabel;
  final String authUsername;
  final bool loggedIn;
  final bool authLoading;
  final String? authError;
  final bool signalConnected;
  final String serverImpl;
  final String publicTcpAddr;
  final String publicUdpAddr;
  final int localUdpPort;
  final List<String> localCandidates;
  final String lastP2pDiag;
  final String? connectingHint;
  final String? toastMessage;
  final int toastSeq;
  final Map<String, String> onlinePeers;
  final List<SavedDeviceModel> savedDevices;
  final List<AccountDeviceModel> accountDevices;
  final bool accountDevicesLoading;
  final List<ControlRecordModel> history;
  final ViewerSessionModel? viewer;
  final int remoteClipboardSeq;

  const MobileAppState({
    this.deviceId = '',
    this.deviceIdFormatted = '',
    this.deviceName = '',
    this.serverHost = '127.0.0.1',
    this.httpPort = 21115,
    this.signalPort = 21116,
    this.relayPort = 21117,
    this.forceRelay = false,
    this.p2pTimeoutMs = 2800,
    this.qualityPreset = 1,
    this.qualityLabel = '1080P',
    this.authUsername = '',
    this.loggedIn = false,
    this.authLoading = false,
    this.authError,
    this.signalConnected = false,
    this.serverImpl = '',
    this.publicTcpAddr = '',
    this.publicUdpAddr = '',
    this.localUdpPort = 0,
    this.localCandidates = const [],
    this.lastP2pDiag = '',
    this.connectingHint,
    this.toastMessage,
    this.toastSeq = 0,
    this.onlinePeers = const {},
    this.savedDevices = const [],
    this.accountDevices = const [],
    this.accountDevicesLoading = false,
    this.history = const [],
    this.viewer,
    this.remoteClipboardSeq = 0,
  });

  factory MobileAppState.fromJson(Map<String, dynamic> json) {
    final onlineMap = <String, String>{};
    if (json['onlinePeers'] is Map) {
      (json['onlinePeers'] as Map).forEach((k, v) {
        onlineMap[k.toString()] = v.toString();
      });
    }
    return MobileAppState(
      deviceId: (json['deviceId'] ?? '').toString(),
      deviceIdFormatted: (json['deviceIdFormatted'] ?? '').toString(),
      deviceName: (json['deviceName'] ?? '').toString(),
      serverHost: (json['serverHost'] ?? '127.0.0.1').toString(),
      httpPort: (json['httpPort'] as num?)?.toInt() ?? 21115,
      signalPort: (json['signalPort'] as num?)?.toInt() ?? 21116,
      relayPort: (json['relayPort'] as num?)?.toInt() ?? 21117,
      forceRelay: json['forceRelay'] == true,
      p2pTimeoutMs: (json['p2pTimeoutMs'] as num?)?.toInt() ?? 2800,
      qualityPreset: (json['qualityPreset'] as num?)?.toInt() ?? 1,
      qualityLabel: (json['qualityLabel'] ?? '1080P').toString(),
      authUsername: (json['authUsername'] ?? '').toString(),
      loggedIn: json['loggedIn'] == true,
      authLoading: json['authLoading'] == true,
      authError: json['authError']?.toString(),
      signalConnected: json['signalConnected'] == true,
      serverImpl: (json['serverImpl'] ?? '').toString(),
      publicTcpAddr: (json['publicTcpAddr'] ?? '').toString(),
      publicUdpAddr: (json['publicUdpAddr'] ?? '').toString(),
      localUdpPort: (json['localUdpPort'] as num?)?.toInt() ?? 0,
      localCandidates: (json['localCandidates'] as List<dynamic>? ?? [])
          .map((e) => e.toString())
          .toList(),
      lastP2pDiag: (json['lastP2pDiag'] ?? '').toString(),
      connectingHint: json['connectingHint']?.toString(),
      toastMessage: json['toastMessage']?.toString(),
      toastSeq: (json['toastSeq'] as num?)?.toInt() ?? 0,
      onlinePeers: onlineMap,
      savedDevices: (json['savedDevices'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(SavedDeviceModel.fromJson)
          .toList(),
      accountDevices: (json['accountDevices'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(AccountDeviceModel.fromJson)
          .toList(),
      accountDevicesLoading: json['accountDevicesLoading'] == true,
      history: (json['history'] as List<dynamic>? ?? [])
          .whereType<Map<String, dynamic>>()
          .map(ControlRecordModel.fromJson)
          .toList(),
      viewer: json['viewer'] is Map<String, dynamic>
          ? ViewerSessionModel.fromJson(json['viewer'] as Map<String, dynamic>)
          : null,
      remoteClipboardSeq: (json['remoteClipboardSeq'] as num?)?.toInt() ?? 0,
    );
  }
}

class QualityOption {
  final int index;
  final String shortLabel;
  final String label;

  const QualityOption(this.index, this.shortLabel, this.label);

  static const List<QualityOption> all = [
    QualityOption(0, '720P', '流畅 (720P)'),
    QualityOption(1, '1080P', '均衡 (1080P)'),
    QualityOption(2, '2K', '2K 超清'),
    QualityOption(3, '4K', '4K 极清'),
    QualityOption(4, '8K', '8K 原画'),
  ];
}

class WinVk {
  static const int backspace = 0x08;
  static const int tab = 0x09;
  static const int enter = 0x0D;
  static const int shift = 0x10;
  static const int control = 0x11;
  static const int alt = 0x12;
  static const int escape = 0x1B;
  static const int space = 0x20;
  static const int pageUp = 0x21;
  static const int pageDown = 0x22;
  static const int end = 0x23;
  static const int home = 0x24;
  static const int left = 0x25;
  static const int up = 0x26;
  static const int right = 0x27;
  static const int down = 0x28;
  static const int delete = 0x2E;
  static const int keyA = 0x41;
  static const int keyC = 0x43;
  static const int keyD = 0x44;
  static const int keyF = 0x46;
  static const int keyV = 0x56;
  static const int keyX = 0x58;
  static const int keyZ = 0x5A;
  static const int lWin = 0x5B;
  static const int f1 = 0x70;
  static const int f4 = 0x73;
  static const int f5 = 0x74;
  static const int f11 = 0x7A;
}

String formatDeviceId(String raw) {
  final digits = raw.replaceAll(RegExp(r'[^0-9]'), '');
  if (digits.length == 9) {
    return '${digits.substring(0, 3)} ${digits.substring(3, 6)} ${digits.substring(6, 9)}';
  }
  return digits;
}

String formatDurationSec(int seconds) {
  if (seconds < 60) return '${seconds}s';
  final m = seconds ~/ 60;
  final s = seconds % 60;
  if (m < 60) return '${m}m ${s}s';
  final h = m ~/ 60;
  final remM = m % 60;
  return '${h}h ${remM}m';
}
