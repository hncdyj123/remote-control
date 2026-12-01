package com.rc.server.service.impl;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.DeviceSessionDTO;
import com.rc.server.common.dto.SignalFrameDTO;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.vo.OnlineDeviceVO;
import com.rc.server.service.DeviceRegistryService;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;
import lombok.extern.slf4j.Slf4j;
import org.springframework.stereotype.Service;

/**
 * 在线设备注册表与信令会话服务实现.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
@Service
public class DeviceRegistryServiceImpl implements DeviceRegistryService {

    private static final int INITIAL_MAP_CAPACITY = 64;

    private final Map<String, OnlineDeviceNode> deviceMap = new ConcurrentHashMap<>(INITIAL_MAP_CAPACITY);
    private final Map<String, DeviceSessionDTO> sessionMap = new ConcurrentHashMap<>(INITIAL_MAP_CAPACITY);

    @Override
    public String registerDevice(
            SignalFrameDTO frame,
            String publicTcpAddr,
            String ownerUsername,
            String authToken,
            long connSeq,
            Consumer<SignalFrameDTO> frameSender,
            Runnable closer) {
        String normId = DeviceIdUtil.normalize(frame.getDeviceId());
        if (normId.isEmpty()) {
            throw new ServiceException("设备识别码格式无效");
        }
        OnlineDeviceNode prev = deviceMap.get(normId);
        String inheritedUdp = prev == null ? null : prev.publicUdpAddr;

        OnlineDeviceNode node = new OnlineDeviceNode(
                normId,
                DeviceIdUtil.resolveDeviceName(normId, frame.getDeviceName()),
                frame.getOsName() == null ? "" : frame.getOsName(),
                ownerUsername == null ? "" : ownerUsername,
                authToken == null ? "" : authToken,
                publicTcpAddr,
                inheritedUdp,
                frame.getLocalAddrs() == null ? Collections.emptyList() : frame.getLocalAddrs(),
                connSeq,
                System.currentTimeMillis(),
                frameSender,
                closer);
        deviceMap.put(normId, node);
        if (log.isInfoEnabled()) {
            log.info("设备注册上线: deviceId={}, user={}, tcpAddr={}", normId, ownerUsername, publicTcpAddr);
        }
        return normId;
    }

    @Override
    public String refreshHeartbeat(String rawDeviceId, List<String> localAddrs) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode node = deviceMap.get(normId);
        if (node == null) {
            return null;
        }
        node.lastSeenMs = System.currentTimeMillis();
        if (localAddrs != null && !localAddrs.isEmpty()) {
            node.localAddrs = localAddrs;
        }
        return node.publicUdpAddr;
    }

    @Override
    public void updatePublicUdpAddr(String rawDeviceId, String publicUdpAddr) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        if (normId.isEmpty()) {
            return;
        }
        OnlineDeviceNode node = deviceMap.get(normId);
        if (node != null) {
            node.publicUdpAddr = publicUdpAddr;
            node.lastSeenMs = System.currentTimeMillis();
        }
    }

    @Override
    public String getPublicUdpAddr(String rawDeviceId) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode node = deviceMap.get(normId);
        return node == null ? null : node.publicUdpAddr;
    }

    @Override
    public String getAuthToken(String rawDeviceId) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode node = deviceMap.get(normId);
        return node == null ? null : node.authToken;
    }

    @Override
    public String getOwnerUsername(String rawDeviceId) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode node = deviceMap.get(normId);
        return node == null ? null : node.ownerUsername;
    }

    @Override
    public void unregisterIfMatch(String normalizedId, long connSeq) {
        if (normalizedId == null || normalizedId.isEmpty()) {
            return;
        }
        deviceMap.computeIfPresent(normalizedId, (key, existing) -> {
            if (Objects.equals(existing.connSeq, connSeq)) {
                if (log.isInfoEnabled()) {
                    log.info("设备连接断开下线: deviceId={}", key);
                }
                return null;
            }
            return existing;
        });
    }

    @Override
    public boolean kickDevice(String rawDeviceId) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode removed = deviceMap.remove(normId);
        if (removed == null) {
            return false;
        }
        removed.closer.run();
        if (log.isInfoEnabled()) {
            log.info("管理员强制下线设备: deviceId={}", normId);
        }
        return true;
    }

    @Override
    public int kickDevicesByOwner(String username) {
        if (username == null || username.trim().isEmpty()) {
            return 0;
        }
        List<String> targetIds = new ArrayList<>();
        for (OnlineDeviceNode node : deviceMap.values()) {
            if (username.equals(node.ownerUsername)) {
                targetIds.add(node.deviceId);
            }
        }
        int kicked = 0;
        for (String id : targetIds) {
            if (kickDevice(id)) {
                kicked++;
            }
        }
        return kicked;
    }

    @Override
    public Map<String, String> queryOnlineMap(List<String> deviceIds) {
        if (deviceIds == null || deviceIds.isEmpty()) {
            return Collections.emptyMap();
        }
        int limit = Math.min(deviceIds.size(), SignalConstant.MAX_QUERY_ONLINE_SIZE);
        int capacity = (int) (limit / 0.75F) + 1;
        Map<String, String> result = new HashMap<>(capacity);
        for (int i = 0; i < limit; i++) {
            String normId = DeviceIdUtil.normalize(deviceIds.get(i));
            OnlineDeviceNode node = deviceMap.get(normId);
            if (node != null) {
                result.put(normId, node.deviceName);
            }
        }
        return result;
    }

    @Override
    public boolean sendToDevice(String rawDeviceId, SignalFrameDTO frame) {
        String normId = DeviceIdUtil.normalize(rawDeviceId);
        OnlineDeviceNode node = deviceMap.get(normId);
        if (node == null) {
            return false;
        }
        node.frameSender.accept(frame);
        return true;
    }

    @Override
    public void saveSession(DeviceSessionDTO sessionDTO) {
        if (sessionDTO != null && sessionDTO.getSessionId() != null) {
            sessionMap.put(sessionDTO.getSessionId(), sessionDTO);
        }
    }

    @Override
    public DeviceSessionDTO getSession(String sessionId) {
        if (sessionId == null) {
            return null;
        }
        return sessionMap.get(sessionId);
    }

    @Override
    public DeviceSessionDTO removeSession(String sessionId) {
        if (sessionId == null) {
            return null;
        }
        return sessionMap.remove(sessionId);
    }

    @Override
    public int countOnlineDevices() {
        return deviceMap.size();
    }

    @Override
    public List<OnlineDeviceVO> listOnlineDevices() {
        List<OnlineDeviceVO> list = new ArrayList<>(deviceMap.size());
        for (OnlineDeviceNode node : deviceMap.values()) {
            list.add(toOnlineVo(node));
        }
        return list;
    }

    @Override
    public Map<String, OnlineDeviceVO> mapOnlineDevices() {
        int capacity = (int) (deviceMap.size() / 0.75F) + 1;
        Map<String, OnlineDeviceVO> map = new HashMap<>(capacity);
        for (OnlineDeviceNode node : deviceMap.values()) {
            map.put(node.deviceId, toOnlineVo(node));
        }
        return map;
    }

    @Override
    public void cleanExpiredEntries() {
        long now = System.currentTimeMillis();
        deviceMap.entrySet().removeIf(entry -> {
            boolean expired = now - entry.getValue().lastSeenMs > SignalConstant.DEVICE_EXPIRE_MS;
            if (expired) {
                entry.getValue().closer.run();
            }
            return expired;
        });
        sessionMap.entrySet().removeIf(entry ->
                now - entry.getValue().getCreatedAtMs() > SignalConstant.SESSION_EXPIRE_MS);
    }

    private OnlineDeviceVO toOnlineVo(OnlineDeviceNode node) {
        return OnlineDeviceVO.builder()
                .deviceId(node.deviceId)
                .deviceName(node.deviceName)
                .osName(node.osName)
                .publicTcpAddr(node.publicTcpAddr)
                .publicUdpAddr(node.publicUdpAddr)
                .localAddrs(node.localAddrs)
                .build();
    }

    private static final class OnlineDeviceNode {
        private final String deviceId;
        private final String deviceName;
        private final String osName;
        private final String ownerUsername;
        private final String authToken;
        private final String publicTcpAddr;
        private volatile String publicUdpAddr;
        private volatile List<String> localAddrs;
        private final Long connSeq;
        private volatile long lastSeenMs;
        private final Consumer<SignalFrameDTO> frameSender;
        private final Runnable closer;

        private OnlineDeviceNode(
                String deviceId,
                String deviceName,
                String osName,
                String ownerUsername,
                String authToken,
                String publicTcpAddr,
                String publicUdpAddr,
                List<String> localAddrs,
                Long connSeq,
                long lastSeenMs,
                Consumer<SignalFrameDTO> frameSender,
                Runnable closer) {
            this.deviceId = deviceId;
            this.deviceName = deviceName;
            this.osName = osName;
            this.ownerUsername = ownerUsername;
            this.authToken = authToken;
            this.publicTcpAddr = publicTcpAddr;
            this.publicUdpAddr = publicUdpAddr;
            this.localAddrs = localAddrs;
            this.connSeq = connSeq;
            this.lastSeenMs = lastSeenMs;
            this.frameSender = frameSender;
            this.closer = closer;
        }
    }
}
