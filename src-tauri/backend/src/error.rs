use serde_json::{json, Value};
#[derive(Debug, Clone)]
pub struct Error {
    pub status: u16,
    pub detail: Value,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            detail: json!(message.into()),
        }
    }
    pub fn fields(status: u16, detail: Value) -> Self {
        Self { status, detail }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(422, message)
    }
    pub fn conflict() -> Self {
        Self::new(409, "配置版本已改变，请刷新后重试")
    }
    pub fn message(&self) -> String {
        self.detail
            .as_str()
            .or_else(|| self.detail["message"].as_str())
            .unwrap_or("操作未完成")
            .to_owned()
    }
    pub fn wire(&self, id: &str) -> Value {
        crate::contracts::envelope(self.status, self.detail.clone(), Some(id))
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::new(503, "文件操作未完成，请检查数据目录权限和磁盘空间")
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::new(503, "数据库操作未完成，请检查数据目录权限或稍后重试")
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::invalid("JSON 配置或参数无效")
    }
}
impl From<String> for Error {
    fn from(value: String) -> Self {
        Self::new(400, value)
    }
}
