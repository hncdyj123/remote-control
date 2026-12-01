package com.rc.server.service;

import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.param.CreateUserParam;
import com.rc.server.common.param.UpdateDeviceParam;
import com.rc.server.common.param.UpdateUserParam;
import com.rc.server.common.vo.AdminDeviceVO;
import com.rc.server.common.vo.LoginVO;
import com.rc.server.common.vo.OnlineDeviceVO;
import com.rc.server.common.vo.UserVO;
import java.util.List;
import java.util.Map;

/**
 * 用户与设备鉴权存储、令牌校验及防扫描拦截服务接口.
 *
 * @author rc-team
 * @since 2026/11/30
 */
public interface AuthStoreService {

    /**
     * 获取当前生效的访问令牌 HMAC 密钥.
     *
     * @return 访问令牌密钥
     */
    String getAuthSecret();

    /**
     * 获取当前生效的中继令牌 HMAC 密钥.
     *
     * @return 中继令牌密钥
     */
    String getRelaySecret();

    /**
     * 用户登录并签发访问令牌.
     *
     * @param username   用户名
     * @param password   明文密码
     * @param clientIp   客户端 IP（用于暴力破解防护）
     * @param signalPort 信令端口
     * @param relayPort  中继端口
     * @return 登录响应视图
     */
    LoginVO login(String username, String password, String clientIp, Integer signalPort, Integer relayPort);

    /**
     * 校验 HTTP Authorization 请求头中的 Bearer 令牌.
     *
     * @param authHeader Authorization 请求头
     * @return 校验通过的令牌声明
     */
    AccessClaimsDTO verifyBearerHeader(String authHeader);

    /**
     * 校验管理员权限（校验 Bearer 令牌且角色为 admin）.
     *
     * @param authHeader Authorization 请求头
     * @return 管理员令牌声明
     */
    AccessClaimsDTO requireAdmin(String authHeader);

    /**
     * 校验原始访问令牌（用于 Netty 信令层，不抛异常）.
     *
     * @param rawToken 原始令牌字符串
     * @return 校验通过返回声明，失败返回 null
     */
    AccessClaimsDTO verifyAccessToken(String rawToken);

    /**
     * 刷新当前用户的访问令牌.
     *
     * @param claims     当前已校验的令牌声明
     * @param signalPort 信令端口
     * @param relayPort  中继端口
     * @return 新签发的登录响应视图
     */
    LoginVO refreshToken(AccessClaimsDTO claims, Integer signalPort, Integer relayPort);

    /**
     * 修改当前用户密码并立即递增 tokenVersion 使旧令牌失效.
     *
     * @param username    用户名
     * @param oldPassword 原密码
     * @param newPassword 新密码
     * @param signalPort  信令端口
     * @param relayPort   中继端口
     * @return 新签发的登录响应视图
     */
    LoginVO changePassword(
            String username, String oldPassword, String newPassword, Integer signalPort, Integer relayPort);

    /**
     * 获取全部用户列表.
     *
     * @return 用户列表视图
     */
    List<UserVO> listUsers();

    /**
     * 管理员新增用户.
     *
     * @param param 新增用户入参
     * @return 新增后的用户视图
     */
    UserVO createUser(CreateUserParam param);

    /**
     * 管理员修改用户信息（密码、启停状态、备注）.
     *
     * @param username 目标用户名
     * @param param    修改入参
     * @return 修改后的用户视图
     */
    UserVO updateUser(String username, UpdateUserParam param);

    /**
     * 管理员删除用户（禁止删除默认 admin）.
     *
     * @param username 目标用户名
     */
    void deleteUser(String username);

    /**
     * 校验设备上线权限并记录/刷新持久化设备档案.
     *
     * @param deviceId   规范化设备识别码
     * @param deviceName 设备名称
     * @param osName     操作系统
     * @param username   当前登录用户名
     * @param role       当前用户角色
     * @param publicIp   客户端公网 IP
     */
    void authorizeAndRecordDevice(
            String deviceId,
            String deviceName,
            String osName,
            String username,
            String role,
            String publicIp);

    /**
     * 合并持久化设备档案与实时在线设备状态，返回后台管理设备列表.
     *
     * @param onlineMap 当前在线设备映射（deviceId -> OnlineDeviceVO）
     * @return 后台设备列表
     */
    List<AdminDeviceVO> listDevices(Map<String, OnlineDeviceVO> onlineMap);

    /**
     * 管理员编辑设备归属、封禁状态或备注.
     *
     * @param deviceId 设备识别码
     * @param param    编辑入参
     * @return 更新后的设备视图
     */
    AdminDeviceVO updateDevice(String deviceId, UpdateDeviceParam param);

    /**
     * 管理员删除设备持久化记录.
     *
     * @param deviceId 设备识别码
     * @return 删除成功返回 true
     */
    boolean deleteDevice(String deviceId);

    /**
     * 查询指定用户自己名下的设备列表（融合实时在线状态）.
     *
     * @param username  当前登录用户名
     * @param onlineMap 当前在线设备映射
     * @return 当前用户设备列表
     */
    List<AdminDeviceVO> listUserDevices(String username, Map<String, OnlineDeviceVO> onlineMap);

    /**
     * 普通用户修改自己名下设备的备注信息.
     *
     * @param username 当前登录用户名
     * @param deviceId 设备识别码
     * @param remark   新备注
     * @return 更新后的设备视图
     */
    AdminDeviceVO updateUserDeviceRemark(String username, String deviceId, String remark);

    /**
     * 普通用户解绑（删除）自己名下的设备记录.
     *
     * @param username 当前登录用户名
     * @param deviceId 设备识别码
     * @return 解绑成功返回 true
     */
    boolean unbindUserDevice(String username, String deviceId);

    /**
     * 判断来源 IP 当前是否处于防扫描封禁期.
     *
     * @param ip 来源 IP
     * @return 被封禁返回 true
     */
    boolean isIpBanned(String ip);

    /**
     * 记录一次来源 IP 的鉴权/协议非法行为，达到阈值自动封禁.
     *
     * @param ip 来源 IP
     */
    void recordAuthFailure(String ip);

    /**
     * 统计当前处于封禁期的扫描 IP 数量.
     *
     * @return 已封禁 IP 数量
     */
    int countBannedIps();

    /**
     * 清理过期的 IP 拦截与登录防爆破记录.
     */
    void cleanupGuards();
}
