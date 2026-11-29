package com.rc.server.common.core;

import lombok.AllArgsConstructor;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 统一 HTTP 响应封装.
 *
 * @param <T> 响应数据类型
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@NoArgsConstructor
@AllArgsConstructor
public class AjaxResult<T> {

    /**
     * 成功状态码.
     */
    public static final int SUCCESS_CODE = 200;

    /**
     * 错误状态码.
     */
    public static final int ERROR_CODE = 500;

    /**
     * 默认成功消息.
     */
    public static final String DEFAULT_SUCCESS_MSG = "操作成功";

    /**
     * 状态码.
     */
    private Integer code;

    /**
     * 提示信息.
     */
    private String msg;

    /**
     * 承载数据.
     */
    private T data;

    /**
     * 构建成功响应.
     *
     * @param data 业务数据
     * @param <T>  数据类型
     * @return 响应结果
     */
    public static <T> AjaxResult<T> success(T data) {
        return new AjaxResult<>(SUCCESS_CODE, DEFAULT_SUCCESS_MSG, data);
    }

    /**
     * 构建无数据成功响应.
     *
     * @return 响应结果
     */
    public static AjaxResult<Void> success() {
        return new AjaxResult<>(SUCCESS_CODE, DEFAULT_SUCCESS_MSG, null);
    }

    /**
     * 构建失败响应.
     *
     * @param msg 错误描述
     * @param <T> 数据类型
     * @return 响应结果
     */
    public static <T> AjaxResult<T> error(String msg) {
        return new AjaxResult<>(ERROR_CODE, msg, null);
    }

    /**
     * 构建指定状态码失败响应.
     *
     * @param code 状态码
     * @param msg  错误描述
     * @param <T>  数据类型
     * @return 响应结果
     */
    public static <T> AjaxResult<T> error(int code, String msg) {
        return new AjaxResult<>(code, msg, null);
    }
}
