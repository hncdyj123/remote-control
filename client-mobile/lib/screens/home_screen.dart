import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controllers/rc_controller.dart';
import '../models/app_state.dart';
import '../theme/app_theme.dart';

class HomeScreen extends StatefulWidget {
  final RcController controller;

  const HomeScreen({super.key, required this.controller});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int _tabIndex = 0;
  final TextEditingController _targetIdCtrl = TextEditingController();
  final TextEditingController _codeCtrl = TextEditingController();
  late final TextEditingController _serverHostCtrl;
  late final TextEditingController _httpPortCtrl;

  @override
  void initState() {
    super.initState();
    final st = widget.controller.state;
    _serverHostCtrl = TextEditingController(text: st.serverHost);
    _httpPortCtrl = TextEditingController(text: st.httpPort.toString());
  }

  @override
  void dispose() {
    _targetIdCtrl.dispose();
    _codeCtrl.dispose();
    _serverHostCtrl.dispose();
    _httpPortCtrl.dispose();
    super.dispose();
  }

  void _startConnect({String? presetId, String? presetCode}) {
    final rawId = (presetId ?? _targetIdCtrl.text).replaceAll(RegExp(r'\D'), '');
    final rawCode = (presetCode ?? _codeCtrl.text).trim();
    if (rawId.length != 9) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('请输入 9 位伙伴设备识别码')),
      );
      return;
    }
    widget.controller.connect(rawId, rawCode);
  }

  Future<void> _promptConnectWithCode(String deviceId, String title,
      {String initialCode = '', bool allowEmpty = false}) async {
    final ctrl = TextEditingController(text: initialCode);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text('连接 $title'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('设备识别码：${formatDeviceId(deviceId)}'),
            const SizedBox(height: 12),
            TextField(
              controller: ctrl,
              autofocus: true,
              decoration: InputDecoration(
                labelText: allowEmpty ? '验证码（同账号开启免密可留空）' : '单次 / 长期验证码',
                border: const OutlineInputBorder(),
              ),
              onSubmitted: (_) => Navigator.pop(ctx, true),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('立即连接'),
          ),
        ],
      ),
    );
    if (confirmed == true) {
      _startConnect(presetId: deviceId, presetCode: ctrl.text.trim());
    }
    ctrl.dispose();
  }

  Future<void> _promptEditRemark(AccountDeviceModel dev) async {
    final ctrl = TextEditingController(text: dev.remark);
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('修改设备备注'),
        content: TextField(
          controller: ctrl,
          autofocus: true,
          decoration: const InputDecoration(
            labelText: '设备备注',
            border: OutlineInputBorder(),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('保存'),
          ),
        ],
      ),
    );
    if (ok == true) {
      widget.controller.updateDeviceRemark(dev.deviceId, ctrl.text.trim());
    }
    ctrl.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final st = widget.controller.state;
    final pages = [
      _buildConnectTab(context, st),
      _buildDevicesTab(context, st),
      _buildHistoryTab(context, st),
      _buildSettingsTab(context, st),
    ];

    return Scaffold(
      appBar: AppBar(
        title: Row(
          children: [
            Container(
              width: 28,
              height: 28,
              decoration: BoxDecoration(
                color: RcColors.accent,
                borderRadius: BorderRadius.circular(8),
              ),
              child: const Icon(
                Icons.desktop_windows_rounded,
                color: Colors.white,
                size: 16,
              ),
            ),
            const SizedBox(width: 10),
            const Text(
              '灵犀控',
              style: TextStyle(fontWeight: FontWeight.w600),
            ),
          ],
        ),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: 12),
            child: Chip(
              avatar: Icon(
                Icons.circle,
                size: 10,
                color: st.signalConnected ? RcColors.ok : RcColors.warn,
              ),
              label: Text(
                st.signalConnected ? '信令在线' : '重连中',
                style: const TextStyle(fontSize: 12),
              ),
              visualDensity: VisualDensity.compact,
            ),
          ),
        ],
      ),
      extendBody: true,
      body: Stack(
        children: [
          Positioned.fill(child: pages[_tabIndex]),
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: _buildFloatingIosTabBar(context),
          ),
        ],
      ),
    );
  }

  Widget _buildFloatingIosTabBar(BuildContext context) {
    final isDark = Theme.of(context).brightness == Brightness.dark;
    const items = [
      (Icons.cast_connected_outlined, Icons.cast_connected, '远程协助'),
      (Icons.devices_outlined, Icons.devices, '设备列表'),
      (Icons.history_outlined, Icons.history, '控制记录'),
      (Icons.tune_outlined, Icons.tune, '设置'),
    ];

    final bgColor = isDark
        ? const Color(0xC7202128)
        : const Color(0xCCFFFFFF);
    final borderColor = isDark
        ? Colors.white.withValues(alpha: 0.16)
        : Colors.white.withValues(alpha: 0.90);
    final sliderBg = isDark
        ? RcColors.accent.withValues(alpha: 0.24)
        : RcColors.accent.withValues(alpha: 0.13);
    final sliderBorder = isDark
        ? const Color(0x4DFF6B86)
        : RcColors.accent.withValues(alpha: 0.22);
    final activeColor = isDark ? const Color(0xFFFF6B86) : RcColors.accent;
    final inactiveColor = isDark
        ? RcColors.darkTextSecondary
        : RcColors.lightTextSecondary;

    final alignX = -1.0 + (2.0 * _tabIndex / (items.length - 1));

    final hasHomeIndicator = MediaQuery.paddingOf(context).bottom > 0;
    return SafeArea(
      top: false,
      child: Padding(
        padding: EdgeInsets.fromLTRB(18, 0, 18, hasHomeIndicator ? 2 : 12),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 380),
            child: Container(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(999),
                boxShadow: [
                  BoxShadow(
                    color: isDark
                        ? Colors.black.withValues(alpha: 0.50)
                        : const Color(0x240F172A),
                    blurRadius: 30,
                    offset: const Offset(0, 10),
                  ),
                ],
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(999),
                child: BackdropFilter(
                  filter: ui.ImageFilter.blur(sigmaX: 26, sigmaY: 26),
                  child: Container(
                    height: 62,
                    padding: const EdgeInsets.all(5),
                    decoration: BoxDecoration(
                      color: bgColor,
                      borderRadius: BorderRadius.circular(999),
                      border: Border.all(color: borderColor, width: 0.8),
                    ),
                    child: LayoutBuilder(
                      builder: (context, constraints) {
                        final slotW = constraints.maxWidth / items.length;
                        return Stack(
                          children: [
                            AnimatedAlign(
                              alignment: Alignment(alignX, 0),
                              duration: const Duration(milliseconds: 260),
                              curve: Curves.easeOutCubic,
                              child: Container(
                                width: slotW,
                                height: double.infinity,
                                decoration: BoxDecoration(
                                  color: sliderBg,
                                  borderRadius: BorderRadius.circular(999),
                                  border: Border.all(
                                    color: sliderBorder,
                                    width: 0.6,
                                  ),
                                ),
                              ),
                            ),
                            Row(
                              children: List.generate(items.length, (i) {
                                final active = i == _tabIndex;
                                final (ico, selIco, label) = items[i];
                                return Expanded(
                                  child: GestureDetector(
                                    behavior: HitTestBehavior.opaque,
                                    onTap: () {
                                      HapticFeedback.selectionClick();
                                      setState(() => _tabIndex = i);
                                      if (i == 1) {
                                        widget.controller.refreshDevices();
                                      }
                                    },
                                    child: Column(
                                      mainAxisAlignment:
                                          MainAxisAlignment.center,
                                      children: [
                                        Icon(
                                          active ? selIco : ico,
                                          size: 21,
                                          color: active
                                              ? activeColor
                                              : inactiveColor,
                                        ),
                                        const SizedBox(height: 2.5),
                                        Text(
                                          label,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: TextStyle(
                                            fontSize: 10.5,
                                            fontWeight: FontWeight.w600,
                                            height: 1.0,
                                            color: active
                                                ? activeColor
                                                : inactiveColor,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                );
                              }),
                            ),
                          ],
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildConnectTab(BuildContext context, MobileAppState st) {
    final scheme = Theme.of(context).colorScheme;
    final onlineSameAccount = st.accountDevices
        .where((d) => d.deviceId != st.deviceId && d.online)
        .toList();

    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 108),
      children: [
        Card(
          elevation: 0,
          color: scheme.surfaceContainerLow,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(16),
            side: BorderSide(color: scheme.outlineVariant),
          ),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    Icon(Icons.desktop_windows, color: scheme.primary),
                    const SizedBox(width: 8),
                    Text(
                      '控制远程电脑',
                      style: Theme.of(context).textTheme.titleMedium?.copyWith(
                            fontWeight: FontWeight.w600,
                          ),
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                TextField(
                  controller: _targetIdCtrl,
                  keyboardType: TextInputType.number,
                  inputFormatters: [
                    FilteringTextInputFormatter.allow(RegExp(r'[0-9 ]')),
                  ],
                  decoration: const InputDecoration(
                    labelText: '伙伴 9 位设备识别码',
                    hintText: '例如 123 456 789',
                    prefixIcon: Icon(Icons.tag),
                    border: OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 12),
                TextField(
                  controller: _codeCtrl,
                  decoration: const InputDecoration(
                    labelText: '验证码（单次 / 长期，同账号免密可留空）',
                    hintText: '6 位动态码或无人值守密码',
                    prefixIcon: Icon(Icons.vpn_key_outlined),
                    border: OutlineInputBorder(),
                  ),
                  onSubmitted: (_) => _startConnect(),
                ),
                if (st.connectingHint != null &&
                    st.connectingHint!.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                      const SizedBox(width: 10),
                      Expanded(
                        child: Text(
                          st.connectingHint!,
                          style: TextStyle(color: scheme.primary),
                        ),
                      ),
                    ],
                  ),
                ],
                const SizedBox(height: 16),
                FilledButton.icon(
                  onPressed: st.connectingHint != null ? null : _startConnect,
                  style: FilledButton.styleFrom(
                    padding: const EdgeInsets.symmetric(vertical: 14),
                  ),
                  icon: const Icon(Icons.play_arrow_rounded),
                  label: const Text('发起远程控制'),
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        if (onlineSameAccount.isNotEmpty) ...[
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(
                '在线同账号电脑 (${onlineSameAccount.length})',
                style: Theme.of(context).textTheme.titleSmall?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
              ),
              TextButton.icon(
                onPressed: widget.controller.refreshDevices,
                icon: const Icon(Icons.refresh, size: 16),
                label: const Text('刷新'),
              ),
            ],
          ),
          const SizedBox(height: 6),
          ...onlineSameAccount.map(
            (d) => Card(
              margin: const EdgeInsets.only(bottom: 8),
              child: ListTile(
                leading: CircleAvatar(
                  backgroundColor: scheme.primaryContainer,
                  foregroundColor: scheme.primary,
                  child: const Icon(Icons.computer),
                ),
                title: Text(d.displayName),
                subtitle: Text('${formatDeviceId(d.deviceId)} · ${d.osName}'),
                trailing: FilledButton.tonal(
                  onPressed: () => _startConnect(presetId: d.deviceId, presetCode: ''),
                  child: const Text('直连'),
                ),
                onTap: () => _promptConnectWithCode(
                  d.deviceId,
                  d.displayName,
                  allowEmpty: true,
                ),
              ),
            ),
          ),
        ],
        if (st.savedDevices.isNotEmpty) ...[
          const SizedBox(height: 10),
          Text(
            '最近连接伙伴',
            style: Theme.of(context).textTheme.titleSmall?.copyWith(
                  fontWeight: FontWeight.w600,
                ),
          ),
          const SizedBox(height: 6),
          ...st.savedDevices.take(5).map((d) {
            final isOnline = st.onlinePeers.containsKey(d.deviceId);
            return Card(
              margin: const EdgeInsets.only(bottom: 8),
              child: ListTile(
                leading: Icon(
                  Icons.circle,
                  size: 12,
                  color: isOnline ? Colors.green : Colors.grey,
                ),
                title: Text(d.alias.isNotEmpty ? d.alias : formatDeviceId(d.deviceId)),
                subtitle: Text(formatDeviceId(d.deviceId)),
                trailing: OutlinedButton(
                  onPressed: () {
                    if (d.savedCode.isNotEmpty) {
                      _startConnect(
                          presetId: d.deviceId, presetCode: d.savedCode);
                    } else {
                      _promptConnectWithCode(d.deviceId, d.alias);
                    }
                  },
                  child: const Text('连接'),
                ),
              ),
            );
          }),
        ],
      ],
    );
  }

  Widget _buildDevicesTab(BuildContext context, MobileAppState st) {
    final myAccountPeers =
        st.accountDevices.where((d) => d.deviceId != st.deviceId).toList();

    return RefreshIndicator(
      onRefresh: () async {
        widget.controller.refreshDevices();
        await Future<void>.delayed(const Duration(milliseconds: 400));
      },
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 108),
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(
                '同账号设备 (${myAccountPeers.length})',
                style: Theme.of(context)
                    .textTheme
                    .titleMedium
                    ?.copyWith(fontWeight: FontWeight.w600),
              ),
              IconButton(
                onPressed: widget.controller.refreshDevices,
                icon: st.accountDevicesLoading
                    ? const SizedBox(
                        width: 18,
                        height: 18,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Icon(Icons.refresh),
              ),
            ],
          ),
          if (myAccountPeers.isEmpty)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 16),
              child: Text('暂无其他同账号设备。在电脑端登录同一账号后即可自动出现在此处。'),
            )
          else
            ...myAccountPeers.map(
              (dev) => Card(
                margin: const EdgeInsets.only(bottom: 10),
                child: ListTile(
                  leading: CircleAvatar(
                    backgroundColor: dev.online
                        ? Colors.green.withValues(alpha: 0.15)
                        : Colors.grey.withValues(alpha: 0.15),
                    child: Icon(
                      Icons.computer,
                      color: dev.online ? Colors.green : Colors.grey,
                    ),
                  ),
                  title: Text(dev.displayName),
                  subtitle: Text(
                    '${formatDeviceId(dev.deviceId)} · ${dev.osName} · ${dev.online ? "在线" : "离线"}',
                  ),
                  trailing: PopupMenuButton<String>(
                    onSelected: (action) {
                      if (action == 'connect') {
                        _startConnect(presetId: dev.deviceId, presetCode: '');
                      } else if (action == 'connect_code') {
                        _promptConnectWithCode(
                          dev.deviceId,
                          dev.displayName,
                          allowEmpty: true,
                        );
                      } else if (action == 'remark') {
                        _promptEditRemark(dev);
                      } else if (action == 'unbind') {
                        widget.controller.unbindDevice(dev.deviceId);
                      }
                    },
                    itemBuilder: (_) => const [
                      PopupMenuItem(value: 'connect', child: Text('免密直连')),
                      PopupMenuItem(
                          value: 'connect_code', child: Text('输验证码连接')),
                      PopupMenuItem(value: 'remark', child: Text('修改备注')),
                      PopupMenuItem(value: 'unbind', child: Text('解绑设备')),
                    ],
                  ),
                  onTap: dev.online
                      ? () => _promptConnectWithCode(
                            dev.deviceId,
                            dev.displayName,
                            allowEmpty: true,
                          )
                      : null,
                ),
              ),
            ),
          const Divider(height: 28),
          Text(
            '伙伴设备簿 (${st.savedDevices.length})',
            style: Theme.of(context)
                .textTheme
                .titleMedium
                ?.copyWith(fontWeight: FontWeight.w600),
          ),
          const SizedBox(height: 8),
          if (st.savedDevices.isEmpty)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 12),
              child: Text('连接过的伙伴设备会自动保存在这里。'),
            )
          else
            ...st.savedDevices.map((dev) {
              final online = st.onlinePeers.containsKey(dev.deviceId);
              return Card(
                margin: const EdgeInsets.only(bottom: 10),
                child: ListTile(
                  leading: Icon(
                    Icons.desktop_mac,
                    color: online ? Colors.green : Colors.grey,
                  ),
                  title: Text(dev.alias.isNotEmpty
                      ? dev.alias
                      : formatDeviceId(dev.deviceId)),
                  subtitle: Text(
                    '${formatDeviceId(dev.deviceId)}${dev.savedCode.isNotEmpty ? " · 已保存长期密码" : ""}',
                  ),
                  trailing: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      FilledButton.tonal(
                        onPressed: () {
                          if (dev.savedCode.isNotEmpty) {
                            _startConnect(
                              presetId: dev.deviceId,
                              presetCode: dev.savedCode,
                            );
                          } else {
                            _promptConnectWithCode(dev.deviceId, dev.alias);
                          }
                        },
                        child: const Text('连接'),
                      ),
                      IconButton(
                        icon: const Icon(Icons.delete_outline),
                        onPressed: () =>
                            widget.controller.removeSavedDevice(dev.deviceId),
                      ),
                    ],
                  ),
                ),
              );
            }),
        ],
      ),
    );
  }

  Widget _buildHistoryTab(BuildContext context, MobileAppState st) {
    if (st.history.isEmpty) {
      return const Center(child: Text('暂无远程控制记录'));
    }
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text('共 ${st.history.length} 条记录'),
              TextButton.icon(
                onPressed: widget.controller.clearHistory,
                icon: const Icon(Icons.delete_sweep_outlined, size: 18),
                label: const Text('清空'),
              ),
            ],
          ),
        ),
        Expanded(
          child: ListView.builder(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 108),
            itemCount: st.history.length,
            itemBuilder: (_, idx) {
              final rec = st.history[idx];
              return Card(
                margin: const EdgeInsets.only(bottom: 8),
                child: ListTile(
                  leading: CircleAvatar(
                    backgroundColor:
                        Theme.of(context).colorScheme.primaryContainer,
                    foregroundColor: Theme.of(context).colorScheme.primary,
                    child: const Icon(Icons.call_made_rounded, size: 18),
                  ),
                  title: Text(
                    '${rec.peerDeviceName.isNotEmpty ? rec.peerDeviceName : formatDeviceId(rec.peerDeviceId)} (${formatDeviceId(rec.peerDeviceId)})',
                  ),
                  subtitle: Text(
                    '${rec.startedAt} · 时长 ${formatDurationSec(rec.durationSec)}\n${rec.transportMode} · ${rec.authType}${rec.resultNote.isNotEmpty ? " · ${rec.resultNote}" : ""}',
                  ),
                  isThreeLine: true,
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  Widget _buildSettingsTab(BuildContext context, MobileAppState st) {
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 108),
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  '本机与账号信息',
                  style: Theme.of(context)
                      .textTheme
                      .titleMedium
                      ?.copyWith(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 10),
                _infoRow('当前账号', st.authUsername),
                _infoRow('本机识别码', st.deviceIdFormatted),
                _infoRow('设备模式', '移动端纯主控（手机控电脑）'),
                _infoRow(
                  '公网 UDP 映射',
                  st.publicUdpAddr.isNotEmpty
                      ? st.publicUdpAddr
                      : '未探测到（请检查 UDP 21116 或代理设置）',
                ),
                if (st.localCandidates.isNotEmpty)
                  _infoRow('本机候选地址', st.localCandidates.join(', ')),
                if (st.lastP2pDiag.isNotEmpty)
                  _infoRow('最近打洞诊断', st.lastP2pDiag),
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  '网络与画质设置',
                  style: Theme.of(context)
                      .textTheme
                      .titleMedium
                      ?.copyWith(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 12),
                TextField(
                  controller: _serverHostCtrl,
                  decoration: const InputDecoration(
                    labelText: '服务器地址',
                    border: OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 10),
                TextField(
                  controller: _httpPortCtrl,
                  keyboardType: TextInputType.number,
                  decoration: const InputDecoration(
                    labelText: '认证端口 (HTTP)',
                    border: OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 10),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: const Text('强制走 TCP 中继'),
                  subtitle: const Text('对称 NAT 或蜂窝网络 P2P 不稳定时可开启'),
                  value: st.forceRelay,
                  onChanged: (v) =>
                      widget.controller.updateNetworkConfig(forceRelay: v),
                ),
                const SizedBox(height: 6),
                DropdownButtonFormField<int>(
                  initialValue: st.qualityPreset.clamp(0, 4),
                  decoration: const InputDecoration(
                    labelText: '默认远控画质',
                    border: OutlineInputBorder(),
                  ),
                  items: QualityOption.all
                      .map((q) => DropdownMenuItem(
                            value: q.index,
                            child: Text(q.label),
                          ))
                      .toList(),
                  onChanged: (v) {
                    if (v != null) {
                      widget.controller.updateNetworkConfig(qualityPreset: v);
                    }
                  },
                ),
                const SizedBox(height: 12),
                FilledButton.tonal(
                  onPressed: () {
                    final port =
                        int.tryParse(_httpPortCtrl.text.trim()) ?? st.httpPort;
                    widget.controller.updateNetworkConfig(
                      serverHost: _serverHostCtrl.text.trim(),
                      httpPort: port,
                    );
                    ScaffoldMessenger.of(context).showSnackBar(
                      const SnackBar(content: Text('网络配置已保存')),
                    );
                  },
                  child: const Text('保存服务器配置'),
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  '外观主题',
                  style: Theme.of(context)
                      .textTheme
                      .titleMedium
                      ?.copyWith(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 10),
                SegmentedButton<ThemeMode>(
                  showSelectedIcon: false,
                  style: const ButtonStyle(
                    padding: WidgetStatePropertyAll(
                      EdgeInsets.symmetric(horizontal: 6),
                    ),
                  ),
                  segments: const [
                    ButtonSegment(
                      value: ThemeMode.system,
                      label: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          '跟随系统',
                          maxLines: 1,
                          softWrap: false,
                        ),
                      ),
                    ),
                    ButtonSegment(
                      value: ThemeMode.light,
                      label: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          '浅色',
                          maxLines: 1,
                          softWrap: false,
                        ),
                      ),
                    ),
                    ButtonSegment(
                      value: ThemeMode.dark,
                      label: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          '深色',
                          maxLines: 1,
                          softWrap: false,
                        ),
                      ),
                    ),
                  ],
                  selected: {widget.controller.themeMode},
                  onSelectionChanged: (set) {
                    widget.controller.setThemeMode(set.first);
                  },
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 18),
        OutlinedButton.icon(
          onPressed: widget.controller.logout,
          style: OutlinedButton.styleFrom(
            foregroundColor: Theme.of(context).colorScheme.error,
            padding: const EdgeInsets.symmetric(vertical: 14),
          ),
          icon: const Icon(Icons.logout_rounded),
          label: const Text('退出登录'),
        ),
      ],
    );
  }

  Widget _infoRow(String label, String value) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 98,
            child: Text(
              label,
              style: const TextStyle(color: Colors.grey),
            ),
          ),
          Expanded(
            child: SelectableText(
              value.isEmpty ? '-' : value,
              style: const TextStyle(fontWeight: FontWeight.w500),
            ),
          ),
        ],
      ),
    );
  }
}
