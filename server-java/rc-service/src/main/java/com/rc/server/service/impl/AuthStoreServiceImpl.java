package com.rc.server.service.impl;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.dto.DeviceRecordDTO;
import com.rc.server.common.dto.PersistedStoreDTO;
import com.rc.server.common.dto.UserRecordDTO;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.common.param.CreateUserParam;
import com.rc.server.common.param.UpdateDeviceParam;
import com.rc.server.common.param.UpdateUserParam;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.common.vo.AdminDeviceVO;
import com.rc.server.common.vo.LoginVO;
import com.rc.server.common.vo.OnlineDeviceVO;
import com.rc.server.common.vo.UserVO;
import com.rc.server.service.AuthStoreService;
import jakarta.annotation.PostConstruct;
import jakarta.annotation.Resource;
import java.io.IOException;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.locks.ReentrantReadWriteLock;
import java.util.regex.Pattern;
import lombok.extern.slf4j.Slf4j;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Service;

/**
 * 用户与设备鉴权存储、令牌校验及防扫描拦截服务实现.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Slf4j
@Service
public class AuthStoreServiceImpl implements AuthStoreService {

    private static final String BEARER_PREFIX = "Bearer ";
    private static final Pattern USERNAME_PATTERN = Pattern.compile("^[a-zA-Z0-9_-]{2,32}$");
    private static final int MIN_PASSWORD_LEN = 6;
    private static final int MAX_PASSWORD_LEN = 64;
    private static final int SECRET_BYTES = 32;
    private static final int SALT_BYTES = 16;
    private static final int DEFAULT_ADMIN_PWD_LEN = 14;
    private static final int INITIAL_MAP_CAPACITY = 32;

    private static final long SCAN_WINDOW_MS = 60_000L;
    private static final int SCAN_FAIL_THRESHOLD = 10;
    private static final long SCAN_BAN_DURATION_MS = 15L * 60L * 1000L;

    private static final long LOGIN_WINDOW_MS = 5L * 60L * 1000L;
    private static final int LOGIN_FAIL_THRESHOLD = 5;
    private static final long LOGIN_LOCK_DURATION_MS = 5L * 60L * 1000L;

    @Value("${rc.server.data-dir:./data}")
    private String dataDir;

    @Value("${rc.server.auth-secret:}")
    private String configuredAuthSecret;

    @Value("${rc.server.relay-secret:}")
    private String configuredRelaySecret;

    @Value("${rc.server.admin-password:}")
    private String configuredAdminPassword;

    @Resource
    private ObjectMapper objectMapper;

    private final ReentrantReadWriteLock rwLock = new ReentrantReadWriteLock();
    private final Map<String, GuardCounter> scanGuardMap = new ConcurrentHashMap<>(INITIAL_MAP_CAPACITY);
    private final Map<String, GuardCounter> loginGuardMap = new ConcurrentHashMap<>(INITIAL_MAP_CAPACITY);

    private Path storePath;
    private PersistedStoreDTO store;

    /**
     * 启动时初始化本地持久化存储、密钥及默认管理员账号.
     */
    @PostConstruct
    public void init() {
        initWithConfig(dataDir, configuredAuthSecret, configuredRelaySecret, configuredAdminPassword);
    }

    /**
     * 使用指定参数初始化存储（供单元测试直接调用）.
     *
     * @param dir          持久化目录
     * @param authSec      配置的访问令牌密钥
     * @param relaySec     配置的中继令牌密钥
     * @param adminInitPwd 配置的管理员初始密码
     */
    public void initWithConfig(String dir, String authSec, String relaySec, String adminInitPwd) {
        rwLock.writeLock().lock();
        try {
            if (objectMapper == null) {
                objectMapper = new ObjectMapper();
            }
            Path baseDir = Paths.get(blankText(dir) ? "./data" : dir.trim());
            Files.createDirectories(baseDir);
            this.storePath = baseDir.resolve("store.json");

            boolean dirty = false;
            if (Files.exists(storePath)) {
                this.store = objectMapper.readValue(storePath.toFile(), PersistedStoreDTO.class);
            }
            if (this.store == null) {
                this.store = PersistedStoreDTO.builder()
                        .users(new HashMap<>(INITIAL_MAP_CAPACITY))
                        .devices(new HashMap<>(INITIAL_MAP_CAPACITY))
                        .build();
                dirty = true;
            }
            if (this.store.getUsers() == null) {
                this.store.setUsers(new HashMap<>(INITIAL_MAP_CAPACITY));
                dirty = true;
            }
            if (this.store.getDevices() == null) {
                this.store.setDevices(new HashMap<>(INITIAL_MAP_CAPACITY));
                dirty = true;
            }
            if (!blankText(authSec)) {
                if (!authSec.trim().equals(this.store.getAuthSecret())) {
                    this.store.setAuthSecret(authSec.trim());
                    dirty = true;
                }
            } else if (blankText(this.store.getAuthSecret())) {
                this.store.setAuthSecret(RelayTokenUtil.randomHex(SECRET_BYTES));
                dirty = true;
            }
            if (!blankText(relaySec)) {
                if (!relaySec.trim().equals(this.store.getRelaySecret())) {
                    this.store.setRelaySecret(relaySec.trim());
                    dirty = true;
                }
            } else if (blankText(this.store.getRelaySecret())) {
                this.store.setRelaySecret(RelayTokenUtil.randomHex(SECRET_BYTES));
                dirty = true;
            }

            if (!this.store.getUsers().containsKey(SignalConstant.DEFAULT_ADMIN_USERNAME)) {
                boolean generated = blankText(adminInitPwd);
                String rawPwd = generated
                        ? RelayTokenUtil.generateRandomPassword(DEFAULT_ADMIN_PWD_LEN)
                        : adminInitPwd.trim();
                long now = System.currentTimeMillis();
                String salt = RelayTokenUtil.randomHex(SALT_BYTES);
                UserRecordDTO admin = UserRecordDTO.builder()
                        .username(SignalConstant.DEFAULT_ADMIN_USERNAME)
                        .passwordSalt(salt)
                        .passwordHash(RelayTokenUtil.hashPassword(salt, rawPwd))
                        .role(SignalConstant.ROLE_ADMIN)
                        .enabled(Boolean.TRUE)
                        .tokenVersion(1L)
                        .remark("系统默认管理员")
                        .createdAtMs(now)
                        .updatedAtMs(now)
                        .build();
                this.store.getUsers().put(admin.getUsername(), admin);
                dirty = true;
                if (generated) {
                    log.warn("================================================================");
                    log.warn("首次启动已自动生成默认管理员账号 | 用户名: admin | 初始密码: {}", rawPwd);
                    log.warn("请尽快登录管理后台修改默认密码（可通过 RC_ADMIN_PASSWORD 预设）");
                    log.warn("================================================================");
                } else if (log.isInfoEnabled()) {
                    log.info("已按配置初始化默认管理员账号: admin");
                }
            }
            if (dirty) {
                persistLocked();
            }
        } catch (IOException ex) {
            throw new ServiceException("初始化鉴权持久化存储失败: " + ex.getMessage(), ex);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public String getAuthSecret() {
        rwLock.readLock().lock();
        try {
            return store.getAuthSecret();
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public String getRelaySecret() {
        rwLock.readLock().lock();
        try {
            return store.getRelaySecret();
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public LoginVO login(
            String username, String password, String clientIp, Integer signalPort, Integer relayPort) {
        String normUser = username == null ? "" : username.trim();
        String guardKey = normUser + "@" + (clientIp == null ? "" : clientIp);
        if (checkLoginLocked(guardKey)) {
            throw new ServiceException(SignalConstant.HTTP_TOO_MANY_REQUESTS, "登录失败次数过多，请 5 分钟后再试");
        }
        rwLock.readLock().lock();
        try {
            UserRecordDTO user = store.getUsers().get(normUser);
            if (user == null || !RelayTokenUtil.verifyPassword(
                    user.getPasswordSalt(), password, user.getPasswordHash())) {
                recordLoginFailure(guardKey);
                recordAuthFailure(clientIp);
                throw new ServiceException(SignalConstant.HTTP_UNAUTHORIZED, "用户名或密码错误");
            }
            if (!Boolean.TRUE.equals(user.getEnabled())) {
                throw new ServiceException(SignalConstant.HTTP_FORBIDDEN, "该账号已被管理员禁用");
            }
            loginGuardMap.remove(guardKey);
            return buildLoginVoLocked(user, signalPort, relayPort);
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public AccessClaimsDTO verifyBearerHeader(String authHeader) {
        if (authHeader == null || !authHeader.startsWith(BEARER_PREFIX)) {
            throw new ServiceException(SignalConstant.HTTP_UNAUTHORIZED, "缺少有效登录令牌，请先登录");
        }
        String rawToken = authHeader.substring(BEARER_PREFIX.length()).trim();
        AccessClaimsDTO claims = verifyAccessToken(rawToken);
        if (claims == null) {
            throw new ServiceException(SignalConstant.HTTP_UNAUTHORIZED, "登录已过期或凭证无效，请重新登录");
        }
        return claims;
    }

    @Override
    public AccessClaimsDTO requireAdmin(String authHeader) {
        AccessClaimsDTO claims = verifyBearerHeader(authHeader);
        if (!SignalConstant.ROLE_ADMIN.equals(claims.getRole())) {
            throw new ServiceException(SignalConstant.HTTP_FORBIDDEN, "需要管理员权限");
        }
        return claims;
    }

    @Override
    public AccessClaimsDTO verifyAccessToken(String rawToken) {
        rwLock.readLock().lock();
        try {
            AccessClaimsDTO claims = RelayTokenUtil.verifyAccessToken(store.getAuthSecret(), rawToken);
            if (claims == null) {
                return null;
            }
            UserRecordDTO user = store.getUsers().get(claims.getUsername());
            if (user == null || !Boolean.TRUE.equals(user.getEnabled())) {
                return null;
            }
            if (!Objects.equals(user.getTokenVersion(), claims.getTokenVersion())) {
                return null;
            }
            return claims;
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public LoginVO refreshToken(AccessClaimsDTO claims, Integer signalPort, Integer relayPort) {
        rwLock.readLock().lock();
        try {
            UserRecordDTO user = store.getUsers().get(claims.getUsername());
            if (user == null || !Boolean.TRUE.equals(user.getEnabled())) {
                throw new ServiceException(SignalConstant.HTTP_UNAUTHORIZED, "用户不存在或已被禁用");
            }
            return buildLoginVoLocked(user, signalPort, relayPort);
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public LoginVO changePassword(
            String username, String oldPassword, String newPassword, Integer signalPort, Integer relayPort) {
        validatePasswordLength(newPassword);
        rwLock.writeLock().lock();
        try {
            UserRecordDTO user = store.getUsers().get(username);
            if (user == null) {
                throw new ServiceException(SignalConstant.HTTP_UNAUTHORIZED, "用户不存在");
            }
            if (!RelayTokenUtil.verifyPassword(user.getPasswordSalt(), oldPassword, user.getPasswordHash())) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "原密码不正确");
            }
            String newSalt = RelayTokenUtil.randomHex(SALT_BYTES);
            user.setPasswordSalt(newSalt);
            user.setPasswordHash(RelayTokenUtil.hashPassword(newSalt, newPassword));
            user.setTokenVersion(safeLong(user.getTokenVersion()) + 1L);
            user.setUpdatedAtMs(System.currentTimeMillis());
            persistLocked();
            return buildLoginVoLocked(user, signalPort, relayPort);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public List<UserVO> listUsers() {
        rwLock.readLock().lock();
        try {
            List<UserVO> result = new ArrayList<>(store.getUsers().size());
            for (UserRecordDTO user : store.getUsers().values()) {
                result.add(toUserVo(user));
            }
            result.sort(Comparator.comparing(UserVO::getUsername));
            return result;
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public UserVO createUser(CreateUserParam param) {
        String username = param.getUsername() == null ? "" : param.getUsername().trim();
        if (!USERNAME_PATTERN.matcher(username).matches()) {
            throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "用户名须为 2~32 位字母、数字、下划线或横线");
        }
        validatePasswordLength(param.getPassword());
        String role = SignalConstant.ROLE_ADMIN.equals(param.getRole())
                ? SignalConstant.ROLE_ADMIN
                : SignalConstant.ROLE_USER;

        rwLock.writeLock().lock();
        try {
            if (store.getUsers().containsKey(username)) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "用户名已存在: " + username);
            }
            long now = System.currentTimeMillis();
            String salt = RelayTokenUtil.randomHex(SALT_BYTES);
            UserRecordDTO record = UserRecordDTO.builder()
                    .username(username)
                    .passwordSalt(salt)
                    .passwordHash(RelayTokenUtil.hashPassword(salt, param.getPassword()))
                    .role(role)
                    .enabled(Boolean.TRUE)
                    .tokenVersion(1L)
                    .remark(param.getRemark() == null ? "" : param.getRemark().trim())
                    .createdAtMs(now)
                    .updatedAtMs(now)
                    .build();
            store.getUsers().put(username, record);
            persistLocked();
            return toUserVo(record);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public UserVO updateUser(String username, UpdateUserParam param) {
        String target = username == null ? "" : username.trim();
        rwLock.writeLock().lock();
        try {
            UserRecordDTO user = store.getUsers().get(target);
            if (user == null) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "用户不存在: " + target);
            }
            if (!blankText(param.getPassword())) {
                validatePasswordLength(param.getPassword());
                String newSalt = RelayTokenUtil.randomHex(SALT_BYTES);
                user.setPasswordSalt(newSalt);
                user.setPasswordHash(RelayTokenUtil.hashPassword(newSalt, param.getPassword()));
                user.setTokenVersion(safeLong(user.getTokenVersion()) + 1L);
            }
            if (param.getEnabled() != null) {
                if (SignalConstant.DEFAULT_ADMIN_USERNAME.equals(target) && !Boolean.TRUE.equals(param.getEnabled())) {
                    throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "不能禁用默认管理员账号");
                }
                if (!Objects.equals(user.getEnabled(), param.getEnabled())) {
                    user.setEnabled(param.getEnabled());
                    user.setTokenVersion(safeLong(user.getTokenVersion()) + 1L);
                }
            }
            if (param.getRemark() != null) {
                user.setRemark(param.getRemark().trim());
            }
            user.setUpdatedAtMs(System.currentTimeMillis());
            persistLocked();
            return toUserVo(user);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public void deleteUser(String username) {
        String target = username == null ? "" : username.trim();
        if (SignalConstant.DEFAULT_ADMIN_USERNAME.equals(target)) {
            throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "不能删除默认管理员账号");
        }
        rwLock.writeLock().lock();
        try {
            UserRecordDTO removed = store.getUsers().remove(target);
            if (removed == null) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "用户不存在: " + target);
            }
            persistLocked();
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public void authorizeAndRecordDevice(
            String deviceId,
            String deviceName,
            String osName,
            String username,
            String role,
            String publicIp) {
        String normId = DeviceIdUtil.normalize(deviceId);
        if (normId.isEmpty()) {
            throw new ServiceException("设备识别码格式无效");
        }
        rwLock.writeLock().lock();
        try {
            long now = System.currentTimeMillis();
            DeviceRecordDTO existing = store.getDevices().get(normId);
            if (existing != null) {
                if (!Boolean.TRUE.equals(existing.getEnabled())) {
                    throw new ServiceException("该设备已被管理员封禁");
                }
                boolean isAdmin = SignalConstant.ROLE_ADMIN.equals(role);
                if (!blankText(existing.getOwnerUsername())
                        && !existing.getOwnerUsername().equals(username)
                        && !isAdmin) {
                    throw new ServiceException("设备已绑定其他账号，请联系管理员修改归属");
                }
                existing.setDeviceName(DeviceIdUtil.resolveDeviceName(normId, deviceName));
                existing.setOsName(osName == null ? "" : osName);
                existing.setLastPublicIp(publicIp == null ? "" : publicIp);
                existing.setLastSeenMs(now);
            } else {
                DeviceRecordDTO created = DeviceRecordDTO.builder()
                        .deviceId(normId)
                        .deviceName(DeviceIdUtil.resolveDeviceName(normId, deviceName))
                        .osName(osName == null ? "" : osName)
                        .ownerUsername(username)
                        .enabled(Boolean.TRUE)
                        .remark("")
                        .lastPublicIp(publicIp == null ? "" : publicIp)
                        .lastSeenMs(now)
                        .createdAtMs(now)
                        .build();
                store.getDevices().put(normId, created);
            }
            persistLocked();
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public List<AdminDeviceVO> listDevices(Map<String, OnlineDeviceVO> onlineMap) {
        rwLock.readLock().lock();
        try {
            List<AdminDeviceVO> list = new ArrayList<>(store.getDevices().size());
            for (DeviceRecordDTO rec : store.getDevices().values()) {
                OnlineDeviceVO online = onlineMap == null ? null : onlineMap.get(rec.getDeviceId());
                list.add(toAdminDeviceVo(rec, online));
            }
            list.sort((a, b) -> {
                int onlineCmp = Boolean.compare(Boolean.TRUE.equals(b.getOnline()), Boolean.TRUE.equals(a.getOnline()));
                if (onlineCmp != 0) {
                    return onlineCmp;
                }
                return Long.compare(safeLong(b.getLastSeenMs()), safeLong(a.getLastSeenMs()));
            });
            return list;
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public AdminDeviceVO updateDevice(String deviceId, UpdateDeviceParam param) {
        String normId = DeviceIdUtil.normalize(deviceId);
        rwLock.writeLock().lock();
        try {
            DeviceRecordDTO rec = store.getDevices().get(normId);
            if (rec == null) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "设备不存在: " + normId);
            }
            if (param.getOwnerUsername() != null && !param.getOwnerUsername().trim().isEmpty()) {
                String owner = param.getOwnerUsername().trim();
                if (!store.getUsers().containsKey(owner)) {
                    throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "归属用户不存在: " + owner);
                }
                rec.setOwnerUsername(owner);
            }
            if (param.getEnabled() != null) {
                rec.setEnabled(param.getEnabled());
            }
            if (param.getRemark() != null) {
                rec.setRemark(param.getRemark().trim());
            }
            persistLocked();
            return toAdminDeviceVo(rec, null);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public boolean deleteDevice(String deviceId) {
        String normId = DeviceIdUtil.normalize(deviceId);
        rwLock.writeLock().lock();
        try {
            DeviceRecordDTO removed = store.getDevices().remove(normId);
            if (removed == null) {
                return false;
            }
            persistLocked();
            return true;
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public List<AdminDeviceVO> listUserDevices(String username, Map<String, OnlineDeviceVO> onlineMap) {
        String owner = username == null ? "" : username.trim();
        rwLock.readLock().lock();
        try {
            List<AdminDeviceVO> list = new ArrayList<>();
            for (DeviceRecordDTO rec : store.getDevices().values()) {
                if (owner.equals(rec.getOwnerUsername())) {
                    OnlineDeviceVO online = onlineMap == null ? null : onlineMap.get(rec.getDeviceId());
                    list.add(toAdminDeviceVo(rec, online));
                }
            }
            list.sort((a, b) -> {
                int onlineCmp = Boolean.compare(
                        Boolean.TRUE.equals(b.getOnline()), Boolean.TRUE.equals(a.getOnline()));
                if (onlineCmp != 0) {
                    return onlineCmp;
                }
                return Long.compare(safeLong(b.getLastSeenMs()), safeLong(a.getLastSeenMs()));
            });
            return list;
        } finally {
            rwLock.readLock().unlock();
        }
    }

    @Override
    public AdminDeviceVO updateUserDeviceRemark(String username, String deviceId, String remark) {
        String owner = username == null ? "" : username.trim();
        String normId = DeviceIdUtil.normalize(deviceId);
        rwLock.writeLock().lock();
        try {
            DeviceRecordDTO rec = store.getDevices().get(normId);
            if (rec == null) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "设备不存在: " + normId);
            }
            if (!owner.equals(rec.getOwnerUsername())) {
                throw new ServiceException(SignalConstant.HTTP_FORBIDDEN, "只能修改自己名下设备的备注");
            }
            rec.setRemark(remark == null ? "" : remark.trim());
            persistLocked();
            return toAdminDeviceVo(rec, null);
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public boolean unbindUserDevice(String username, String deviceId) {
        String owner = username == null ? "" : username.trim();
        String normId = DeviceIdUtil.normalize(deviceId);
        rwLock.writeLock().lock();
        try {
            DeviceRecordDTO rec = store.getDevices().get(normId);
            if (rec == null) {
                throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "设备不存在: " + normId);
            }
            if (!owner.equals(rec.getOwnerUsername())) {
                throw new ServiceException(SignalConstant.HTTP_FORBIDDEN, "只能解绑自己名下的设备");
            }
            store.getDevices().remove(normId);
            persistLocked();
            return true;
        } finally {
            rwLock.writeLock().unlock();
        }
    }

    @Override
    public boolean isIpBanned(String ip) {
        if (blankText(ip) || checkLoopbackIp(ip)) {
            return false;
        }
        GuardCounter counter = scanGuardMap.get(ip);
        if (counter == null) {
            return false;
        }
        return counter.bannedUntilMs > System.currentTimeMillis();
    }

    @Override
    public void recordAuthFailure(String ip) {
        if (blankText(ip) || checkLoopbackIp(ip)) {
            return;
        }
        long now = System.currentTimeMillis();
        scanGuardMap.compute(ip, (key, existing) -> {
            GuardCounter counter = existing == null ? new GuardCounter(now) : existing;
            if (now - counter.windowStartMs > SCAN_WINDOW_MS) {
                counter.windowStartMs = now;
                counter.failCount = 0;
            }
            counter.failCount++;
            if (counter.failCount >= SCAN_FAIL_THRESHOLD) {
                counter.bannedUntilMs = now + SCAN_BAN_DURATION_MS;
                counter.failCount = 0;
                log.warn("检测到高频非法探测或鉴权失败，已封禁来源 IP 15 分钟: {}", key);
            }
            return counter;
        });
    }

    @Override
    public int countBannedIps() {
        long now = System.currentTimeMillis();
        int count = 0;
        for (GuardCounter counter : scanGuardMap.values()) {
            if (counter.bannedUntilMs > now) {
                count++;
            }
        }
        return count;
    }

    @Override
    public void cleanupGuards() {
        long now = System.currentTimeMillis();
        scanGuardMap.entrySet().removeIf(e ->
                e.getValue().bannedUntilMs <= now && now - e.getValue().windowStartMs > SCAN_WINDOW_MS);
        loginGuardMap.entrySet().removeIf(e ->
                e.getValue().bannedUntilMs <= now && now - e.getValue().windowStartMs > LOGIN_WINDOW_MS);
    }

    private boolean checkLoginLocked(String guardKey) {
        GuardCounter counter = loginGuardMap.get(guardKey);
        return counter != null && counter.bannedUntilMs > System.currentTimeMillis();
    }

    private void recordLoginFailure(String guardKey) {
        long now = System.currentTimeMillis();
        loginGuardMap.compute(guardKey, (key, existing) -> {
            GuardCounter counter = existing == null ? new GuardCounter(now) : existing;
            if (now - counter.windowStartMs > LOGIN_WINDOW_MS) {
                counter.windowStartMs = now;
                counter.failCount = 0;
            }
            counter.failCount++;
            if (counter.failCount >= LOGIN_FAIL_THRESHOLD) {
                counter.bannedUntilMs = now + LOGIN_LOCK_DURATION_MS;
                counter.failCount = 0;
            }
            return counter;
        });
    }

    private LoginVO buildLoginVoLocked(UserRecordDTO user, Integer signalPort, Integer relayPort) {
        long version = safeLong(user.getTokenVersion());
        String token = RelayTokenUtil.issueAccessToken(
                store.getAuthSecret(), user.getUsername(), user.getRole(), version);
        AccessClaimsDTO claims = RelayTokenUtil.verifyAccessToken(store.getAuthSecret(), token);
        long expiresAt = claims == null ? System.currentTimeMillis() + SignalConstant.ACCESS_TOKEN_TTL_MS
                : claims.getExpiresAt();
        return LoginVO.builder()
                .username(user.getUsername())
                .role(user.getRole())
                .accessToken(token)
                .expiresAt(expiresAt)
                .signalPort(signalPort)
                .relayPort(relayPort)
                .build();
    }

    private void persistLocked() {
        try {
            Path tmpPath = storePath.resolveSibling("store.json.tmp");
            ObjectMapper prettyMapper = objectMapper.copy().enable(SerializationFeature.INDENT_OUTPUT);
            prettyMapper.writeValue(tmpPath.toFile(), store);
            Files.move(tmpPath, storePath, StandardCopyOption.REPLACE_EXISTING);
        } catch (IOException ex) {
            throw new ServiceException("写入鉴权数据文件失败: " + ex.getMessage(), ex);
        }
    }

    private UserVO toUserVo(UserRecordDTO user) {
        return UserVO.builder()
                .username(user.getUsername())
                .role(user.getRole())
                .enabled(user.getEnabled())
                .remark(user.getRemark() == null ? "" : user.getRemark())
                .createdAtMs(user.getCreatedAtMs())
                .updatedAtMs(user.getUpdatedAtMs())
                .build();
    }

    private AdminDeviceVO toAdminDeviceVo(DeviceRecordDTO rec, OnlineDeviceVO online) {
        return AdminDeviceVO.builder()
                .deviceId(rec.getDeviceId())
                .deviceName(online != null ? online.getDeviceName() : rec.getDeviceName())
                .osName(online != null ? online.getOsName() : rec.getOsName())
                .ownerUsername(rec.getOwnerUsername() == null ? "" : rec.getOwnerUsername())
                .enabled(Boolean.TRUE.equals(rec.getEnabled()))
                .online(online != null)
                .publicTcpAddr(online == null ? "" : online.getPublicTcpAddr())
                .publicUdpAddr(online == null ? "" : online.getPublicUdpAddr())
                .lastPublicIp(rec.getLastPublicIp() == null ? "" : rec.getLastPublicIp())
                .lastSeenMs(rec.getLastSeenMs())
                .remark(rec.getRemark() == null ? "" : rec.getRemark())
                .build();
    }

    private void validatePasswordLength(String pwd) {
        if (pwd == null || pwd.length() < MIN_PASSWORD_LEN || pwd.length() > MAX_PASSWORD_LEN) {
            throw new ServiceException(SignalConstant.HTTP_BAD_REQUEST, "密码长度须在 6~64 位之间");
        }
    }

    private long safeLong(Long val) {
        return val == null ? 0L : val;
    }

    private boolean blankText(String str) {
        return str == null || str.trim().isEmpty();
    }

    private boolean checkLoopbackIp(String ip) {
        try {
            return InetAddress.getByName(ip.trim()).isLoopbackAddress();
        } catch (UnknownHostException ex) {
            log.debug("解析客户端 IP 失败，按非回环处理: ip={}", ip);
            return false;
        }
    }

    private static final class GuardCounter {
        private long windowStartMs;
        private int failCount;
        private long bannedUntilMs;

        private GuardCounter(long windowStartMs) {
            this.windowStartMs = windowStartMs;
        }
    }
}
