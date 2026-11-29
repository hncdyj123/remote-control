package com.rc.server.handler;

import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.exception.ServiceException;
import lombok.extern.slf4j.Slf4j;
import org.springframework.validation.BindException;
import org.springframework.validation.FieldError;
import org.springframework.web.bind.MethodArgumentNotValidException;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.RestControllerAdvice;

/**
 * Web 层全局异常处理器.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
@RestControllerAdvice
public class GlobalExceptionHandler {

    private static final int BAD_REQUEST_CODE = 400;

    /**
     * 处理自定义业务异常.
     *
     * @param ex 业务异常
     * @return 统一错误响应
     */
    @ExceptionHandler(ServiceException.class)
    public AjaxResult<Void> handleServiceException(ServiceException ex) {
        log.warn("业务异常: {}", ex.getMessage());
        int code = ex.getCode() == null ? AjaxResult.ERROR_CODE : ex.getCode();
        return AjaxResult.error(code, ex.getMessage());
    }

    /**
     * 处理请求体参数校验异常.
     *
     * @param ex 参数校验异常
     * @return 统一错误响应
     */
    @ExceptionHandler(MethodArgumentNotValidException.class)
    public AjaxResult<Void> handleValidException(MethodArgumentNotValidException ex) {
        FieldError fieldError = ex.getBindingResult().getFieldError();
        String msg = fieldError == null ? "请求参数不合法" : fieldError.getDefaultMessage();
        return AjaxResult.error(BAD_REQUEST_CODE, msg);
    }

    /**
     * 处理表单绑定异常.
     *
     * @param ex 绑定异常
     * @return 统一错误响应
     */
    @ExceptionHandler(BindException.class)
    public AjaxResult<Void> handleBindException(BindException ex) {
        FieldError fieldError = ex.getBindingResult().getFieldError();
        String msg = fieldError == null ? "请求参数绑定失败" : fieldError.getDefaultMessage();
        return AjaxResult.error(BAD_REQUEST_CODE, msg);
    }

    /**
     * 兜底处理未预期系统异常.
     *
     * @param ex 系统异常
     * @return 统一错误响应
     */
    @ExceptionHandler(Exception.class)
    public AjaxResult<Void> handleUnexpectedException(Exception ex) {
        log.error("系统未预期异常", ex);
        return AjaxResult.error("服务器内部繁忙，请稍后重试");
    }
}
