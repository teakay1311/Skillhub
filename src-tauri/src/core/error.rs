use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Validation,
    Conflict,
    SecurityBlocked,
    PermissionDenied,
    NotFound,
    NetworkOrQuota,
    RevisionMismatch,
    Cancelled,
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppErrorPayload {
    pub kind: ErrorKind,
    pub code: String,
    pub title: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Error)]
#[error("{title}: {message}")]
pub struct AppError {
    pub kind: ErrorKind,
    pub code: String,
    pub title: String,
    pub message: String,
    pub field: Option<String>,
    pub retry_after_secs: Option<u64>,
    pub data: Option<serde_json::Value>,
}

impl AppError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Validation,
            code: "VALIDATION_ERROR".into(),
            title: "Dữ liệu không hợp lệ".into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn validation_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Validation,
            code: "VALIDATION_ERROR".into(),
            title: "Dữ liệu không hợp lệ".into(),
            message: message.into(),
            field: Some(field.into()),
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn security_blocked(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::SecurityBlocked,
            code: "SECURITY_BLOCKED".into(),
            title: title.into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn conflict(code: impl Into<String>, title: impl Into<String>, message: impl Into<String>, data: Option<serde_json::Value>) -> Self {
        Self {
            kind: ErrorKind::Conflict,
            code: code.into(),
            title: title.into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data,
        }
    }

    pub fn permission(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::PermissionDenied,
            code: "PERMISSION_DENIED".into(),
            title: "Không có quyền truy cập".into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::NotFound,
            code: "NOT_FOUND".into(),
            title: "Không tìm thấy dữ liệu".into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn network(code: impl Into<String>, title: impl Into<String>, message: impl Into<String>, retry_after_secs: Option<u64>) -> Self {
        Self {
            kind: ErrorKind::NetworkOrQuota,
            code: code.into(),
            title: title.into(),
            message: message.into(),
            field: None,
            retry_after_secs,
            data: None,
        }
    }

    pub fn revision_mismatch(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::RevisionMismatch,
            code: "REVISION_MISMATCH".into(),
            title: "Dữ liệu đã thay đổi".into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn cancelled() -> Self {
        Self {
            kind: ErrorKind::Cancelled,
            code: "CANCELLED".into(),
            title: "Đã hủy thao tác".into(),
            message: "Thao tác đã được dừng an toàn theo yêu cầu.".into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Internal,
            code: "INTERNAL_ERROR".into(),
            title: "Không thể thực hiện".into(),
            message: message.into(),
            field: None,
            retry_after_secs: None,
            data: None,
        }
    }

    pub fn to_payload(&self) -> AppErrorPayload {
        AppErrorPayload {
            kind: self.kind.clone(),
            code: self.code.clone(),
            title: self.title.clone(),
            message: self.message.clone(),
            field: self.field.clone(),
            retry_after_secs: self.retry_after_secs,
            data: self.data.clone(),
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_payload().serialize(serializer)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::internal(format!("Lỗi cơ sở dữ liệu cục bộ: {}", e))
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            AppError::permission("Không có quyền đọc hoặc ghi tại đường dẫn này.")
        } else {
            AppError::internal(format!("Lỗi hệ thống tệp: {}", e))
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::internal(format!("Lỗi định dạng dữ liệu JSON: {}", e))
    }
}

impl From<walkdir::Error> for AppError {
    fn from(e: walkdir::Error) -> Self {
        if let Some(io) = e.io_error() {
            if io.kind() == std::io::ErrorKind::PermissionDenied {
                return AppError::permission("Không có quyền đọc thư mục.");
            }
        }
        AppError::internal(format!("Lỗi duyệt thư mục: {}", e))
    }
}

pub type AppResult<T> = Result<T, AppError>;
