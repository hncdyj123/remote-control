package com.rc.server.service;

import com.rc.server.common.dto.DeviceSessionDTO;
import com.rc.server.common.dto.SignalFrameDTO;
import com.rc.server.common.vo.OnlineDeviceVO;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;

/**
 * 在线设备注册表与信令会话服务接口.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public interface DeviceRegistryService {

    /**
     * 注册或刷新上线设备.
     *
     * @param frame         注册请求帧
     * @param publicTcpAddr 客户端公网 TCP 地址
     * @param ownerUsername 归属用户名
     * @param authToken     当前连接鉴权令牌（用于校验 UDP 探测签名）
     * @param connSeq       连接唯一序号
     * @param frameSender   下行信令发送器
     * @param closer        底层连接关闭器
     * @return 规范化后的设备识别码
     */
    String registerDevice(
            SignalFrameDTO frame,
            String publicTcpAddr,
            String ownerUsername,
            String authToken,
            long connSeq,
            Consumer<SignalFrameDTO> frameSender,
            Runnable closer);

    /**
     * 处理设备心跳并返回最新公网 UDP 反射地址.
     *
     * @param rawDeviceId 设备识别码
     * @param localAddrs  最新局域网地址列表
     * @return 已记录的公网 UDP 地址，未探测时返回 null
     */
    String refreshHeartbeat(String rawDeviceId, List<String> localAddrs);

    /**
     * 更新设备通过 UDP 探测上报的公网映射地址.
     *
     * @param rawDeviceId   设备识别码
     * @param publicUdpAddr 观测到的公网 UDP 地址
     */
    void updatePublicUdpAddr(String rawDeviceId, String publicUdpAddr);

    /**
     * 获取设备的公网 UDP 反射地址.
     *
     * @param rawDeviceId 设备识别码
     * @return 公网 UDP 地址，不存在返回 null
     */
    String getPublicUdpAddr(String rawDeviceId);

    /**
     * 获取当前在线设备关联的访问令牌（用于 UDP 探测 HMAC 校验）.
     *
     * @param rawDeviceId 设备识别码
     * @return 访问令牌，不在线返回 null
     */
    String getAuthToken(String rawDeviceId);

    /**
     * 获取当前在线设备的归属用户名.
     *
     * @param rawDeviceId 设备识别码
     * @return 归属用户名，不在线返回 null
     */
    String getOwnerUsername(String rawDeviceId);

    /**
     * 按连接序号移除断开的设备.
     *
     * @param normalizedId 规范化识别码
     * @param connSeq      连接序号
     */
    void unregisterIfMatch(String normalizedId, long connSeq);

    /**
     * 强制指定设备下线.
     *
     * @param rawDeviceId 目标设备识别码
     * @return 是否成功下线
     */
    boolean kickDevice(String rawDeviceId);

    /**
     * 强制指定用户下的所有在线设备下线.
     *
     * @param username 归属用户名
     * @return 下线设备数量
     */
    int kickDevicesByOwner(String username);

    /**
     * 批量查询指定识别码的在线状态（单次上限 50 个）.
     *
     * @param deviceIds 待查识别码列表
     * @return 在线设备映射（识别码 -> 设备名）
     */
    Map<String, String> queryOnlineMap(List<String> deviceIds);

    /**
     * 向指定在线设备投递信令帧.
     *
     * @param rawDeviceId 目标设备识别码
     * @param frame       信令帧
     * @return 在线且投递成功返回 true
     */
    boolean sendToDevice(String rawDeviceId, SignalFrameDTO frame);

    /**
     * 保存协商中的远控会话上下文.
     *
     * @param sessionDTO 会话信息
     */
    void saveSession(DeviceSessionDTO sessionDTO);

    /**
     * 查询远控会话上下文.
     *
     * @param sessionId 会话 ID
     * @return 会话信息，不存在返回 null
     */
    DeviceSessionDTO getSession(String sessionId);

    /**
     * 移除远控会话上下文.
     *
     * @param sessionId 会话 ID
     * @return 被移除的会话，不存在返回 null
     */
    DeviceSessionDTO removeSession(String sessionId);

    /**
     * 获取当前在线设备数量.
     *
     * @return 在线设备总数
     */
    int countOnlineDevices();

    /**
     * 获取全部在线设备视图列表.
     *
     * @return 在线设备列表
     */
    List<OnlineDeviceVO> listOnlineDevices();

    /**
     * 获取在线设备映射表（deviceId -> OnlineDeviceVO）.
     *
     * @return 在线设备映射
     */
    Map<String, OnlineDeviceVO> mapOnlineDevices();

    /**
     * 清理过期设备与超时会话.
     */
    void cleanExpiredEntries();
}
