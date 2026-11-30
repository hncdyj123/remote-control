package com.rc.server.handler;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.exception.ServiceException;
import lombok.extern.slf4j.Slf4j;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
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

    /**
     * 处理自定义业务异常，透传 400/401/403/429 等标准 HTTP 状态码.
     *
     * @param ex 业务异常
     * @return 统一错误响应
     */
    @ExceptionHandler(ServiceException.class)
    public ResponseEntity<AjaxResult<Void>> handleServiceException(ServiceException ex) {
        log.warn("业务异常: {}", ex.getMessage());
        int code = ex.getCode() == null ? AjaxResult.ERROR_CODE : ex.getCode();
        HttpStatus status = resolveHttpStatus(code);
        return ResponseEntity.status(status).body(AjaxResult.error(code, ex.getMessage()));
    }

    /**
     * 处理请求体参数校验异常.
     *
     * @param ex 参数校验异常
     * @return 统一错误响应
     */
    @ExceptionHandler(MethodArgumentNotValidException.class)
    public ResponseEntity<AjaxResult<Void>> handleValidException(MethodArgumentNotValidException ex) {
        FieldError fieldError = ex.getBindingResult().getFieldError();
        String msg = fieldError == null ? "请求参数不合法" : fieldError.getDefaultMessage();
        return ResponseEntity.badRequest().body(AjaxResult.error(SignalConstant.HTTP_BAD_REQUEST, msg));
    }

    /**
     * 处理表单绑定异常.
     *
     * @param ex 绑定异常
     * @return 统一错误响应
     */
    @ExceptionHandler(BindException.class)
    public ResponseEntity<AjaxResult<Void>> handleBindException(BindException ex) {
        FieldError fieldError = ex.getBindingResult().getFieldError();
        String msg = fieldError == null ? "请求参数绑定失败" : fieldError.getDefaultMessage();
        return ResponseEntity.badRequest().body(AjaxResult.error(SignalConstant.HTTP_BAD_REQUEST, msg));
    }

    /**
     * 兜底处理未预期系统异常.
     *
     * @param ex 系统异常
     * @return 统一错误响应
     */
    @ExceptionHandler(Exception.class)
    public ResponseEntity<AjaxResult<Void>> handleUnexpectedException(Exception ex) {
        log.error("系统未预期异常", ex);
        return ResponseEntity.status(HttpStatus.INTERNAL_SERVER_ERROR)
                .body(AjaxResult.error("服务器内部繁忙，请稍后重试"));
    }

    private HttpStatus resolveHttpStatus(int code) {
        switch (code) {
            case SignalConstant.HTTP_BAD_REQUEST:
                return HttpStatus.BAD_REQUEST;
            case SignalConstant.HTTP_UNAUTHORIZED:
                return HttpStatus.UNAUTHORIZED;
            case SignalConstant.HTTP_FORBIDDEN:
                return HttpStatus.FORBIDDEN;
            case SignalConstant.HTTP_TOO_MANY_REQUESTS:
                return HttpStatus.TOO_MANY_REQUESTS;
            default:
                return HttpStatus.OK;
        }
    }
}
