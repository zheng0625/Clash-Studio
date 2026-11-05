use serde_json::{json, Value};

/// Preserve the existing HTTP error contract, including legacy `detail`.
pub fn envelope(status: u16, detail: Value, operation_id: Option<&str>) -> Value {
    let code = match status {
        400 | 422 => "INVALID_REQUEST",
        403 => "FORBIDDEN",
        404 => "NOT_FOUND",
        409 => "CONFLICT",
        413 => "LIMIT_EXCEEDED",
        428 => "PERMISSION_REQUIRED",
        429 => "BUSY",
        501 => "UNSUPPORTED",
        502 => "CORE_UNCONFIRMED",
        503 => "UNAVAILABLE",
        504 => "TIMEOUT",
        _ => "INTERNAL_ERROR",
    };
    let message = detail.get("message").cloned().unwrap_or_else(|| {
        if detail.is_string() {
            detail.clone()
        } else {
            json!("配置或参数无效")
        }
    });
    let mut error = json!({
        "code": detail.get("code").cloned().unwrap_or(json!(code)),
        "message": message,
        "retryable": detail.get("retryable").cloned().unwrap_or(json!(matches!(status, 409 | 429) || status >= 500)),
        "operation_id": detail.get("operation_id").filter(|v| !v.is_null() && **v != json!("")).cloned().unwrap_or(json!(operation_id)),
    });
    if let Some(rollback) = detail.get("rollback") {
        error["rollback"] = rollback.clone();
    }
    json!({"detail": detail, "error": error})
}
