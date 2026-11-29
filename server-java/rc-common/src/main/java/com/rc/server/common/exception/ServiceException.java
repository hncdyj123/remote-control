package com.rc.server.common.exception;

import java.io.Serial;

/**
 * 统一业务异常.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public class ServiceException extends RuntimeException {

    @Serial
    private static final long serialVersionUID = 1L;

    /**
     * 业务状态码.
     */
    private final Integer code;

    /**
     * 使用错误描述构建异常.
     *
     * @param message 错误描述
     */
    public ServiceException(String message) {
        super(message);
        this.code = 500;
    }

    /**
     * 使用状态码与错误描述构建异常.
     *
     * @param code    状态码
     * @param message 错误描述
     */
    public ServiceException(Integer code, String message) {
        super(message);
        this.code = code;
    }

    /**
     * 使用错误描述与原始异常构建异常.
     *
     * @param message 错误描述
     * @param cause   根因异常
     */
    public ServiceException(String message, Throwable cause) {
        super(message, cause);
        this.code = 500;
    }

    /**
     * 获取业务错误码.
     *
     * @return 错误码
     */
    public Integer getCode() {
        return code;
    }
}
