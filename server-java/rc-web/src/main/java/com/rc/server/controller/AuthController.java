package com.rc.server.controller;

import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.param.ChangePasswordParam;
import com.rc.server.common.param.LoginParam;
import com.rc.server.common.vo.LoginVO;
import com.rc.server.config.ServerProperties;
import com.rc.server.service.AuthStoreService;
import io.swagger.v3.oas.annotations.Operation;
import io.swagger.v3.oas.annotations.tags.Tag;
import jakarta.annotation.Resource;
import jakarta.servlet.http.HttpServletRequest;
import org.springframework.validation.annotation.Validated;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestHeader;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

/**
 * 用户登录、令牌刷新与个人密码修改控制器.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Validated
@RestController
@RequestMapping("/api/auth")
@Tag(name = "认证鉴权", description = "客户端与管理后台登录及令牌管理")
public class AuthController {

    private static final String AUTHORIZATION_HEADER = "Authorization";
    private static final String X_FORWARDED_FOR = "X-Forwarded-For";

    @Resource
    private AuthStoreService authStoreService;

    @Resource
    private ServerProperties serverProperties;

    /**
     * 用户名密码登录并签发访问令牌.
     *
     * @param param   登录入参
     * @param request HTTP 请求对象
     * @return 登录视图
     */
    @PostMapping("/login")
    @Operation(summary = "账号密码登录")
    public AjaxResult<LoginVO> login(@Validated @RequestBody LoginParam param, HttpServletRequest request) {
        String clientIp = extractClientIp(request);
        LoginVO vo = authStoreService.login(
                param.getUsername(),
                param.getPassword(),
                clientIp,
                serverProperties.getSignalPort(),
                serverProperties.getRelayPort());
        return AjaxResult.success(vo);
    }

    /**
     * 查询当前令牌对应的用户信息.
     *
     * @param authHeader Authorization 请求头
     * @return 当前令牌声明
     */
    @GetMapping("/me")
    @Operation(summary = "查询当前登录用户信息")
    public AjaxResult<AccessClaimsDTO> me(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader) {
        return AjaxResult.success(authStoreService.verifyBearerHeader(authHeader));
    }

    /**
     * 刷新当前访问令牌.
     *
     * @param authHeader Authorization 请求头
     * @return 刷新后的登录视图
     */
    @PostMapping("/refresh")
    @Operation(summary = "刷新访问令牌")
    public AjaxResult<LoginVO> refresh(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader) {
        AccessClaimsDTO claims = authStoreService.verifyBearerHeader(authHeader);
        return AjaxResult.success(authStoreService.refreshToken(
                claims, serverProperties.getSignalPort(), serverProperties.getRelayPort()));
    }

    /**
     * 修改当前用户密码并签发新令牌.
     *
     * @param authHeader Authorization 请求头
     * @param param      修改密码入参
     * @return 新令牌视图
     */
    @PostMapping("/change-password")
    @Operation(summary = "修改当前账号密码")
    public AjaxResult<LoginVO> changePassword(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @Validated @RequestBody ChangePasswordParam param) {
        AccessClaimsDTO claims = authStoreService.verifyBearerHeader(authHeader);
        LoginVO vo = authStoreService.changePassword(
                claims.getUsername(),
                param.getOldPassword(),
                param.getNewPassword(),
                serverProperties.getSignalPort(),
                serverProperties.getRelayPort());
        return AjaxResult.success(vo);
    }

    private String extractClientIp(HttpServletRequest request) {
        String forwarded = request.getHeader(X_FORWARDED_FOR);
        if (forwarded != null && !forwarded.trim().isEmpty()) {
            int commaIdx = forwarded.indexOf(',');
            return (commaIdx > 0 ? forwarded.substring(0, commaIdx) : forwarded).trim();
        }
        return request.getRemoteAddr();
    }
}
