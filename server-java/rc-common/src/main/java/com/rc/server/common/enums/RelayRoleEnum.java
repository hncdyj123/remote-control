package com.rc.server.common.enums;

/**
 * 中继通道端角色枚举.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public enum RelayRoleEnum {

    /**
     * 主控端角色.
     */
    CONTROLLER("CONTROLLER"),

    /**
     * 被控端角色.
     */
    CONTROLLED("CONTROLLED");

    private final String code;

    RelayRoleEnum(String code) {
        this.code = code;
    }

    /**
     * 获取角色编码.
     *
     * @return 编码字符串
     */
    public String getCode() {
        return code;
    }

    /**
     * 解析中继角色枚举.
     *
     * @param raw 原始角色名
     * @return 角色枚举，非法返回 null
     */
    public static RelayRoleEnum fromCode(String raw) {
        if (raw == null || raw.isEmpty()) {
            return null;
        }
        for (RelayRoleEnum role : values()) {
            if (role.code.equalsIgnoreCase(raw)) {
                return role;
            }
        }
        return null;
    }
}
