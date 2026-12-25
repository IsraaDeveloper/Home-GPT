use std::fmt;

/// Error yang bisa dikirim ke frontend. `code` stabil untuk ditangani UI,
/// `message` berbahasa Indonesia dan siap ditampilkan.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new("validation", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not_found", message)
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::new("network", message)
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::new("auth", message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::new("database", format!("Kesalahan database: {e}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::new("serialization", format!("Kesalahan data: {e}"))
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        AppError::network(reqwest_message(&e))
    }
}

/// Pesan error jaringan yang bisa dibaca manusia.
pub fn reqwest_message(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "Waktu koneksi habis. Server tidak merespons.".into();
    }
    if e.is_connect() {
        return "Tidak bisa terhubung ke server. Periksa base URL dan koneksi internet.".into();
    }
    format!("Permintaan gagal: {e}")
}

pub type AppResult<T> = Result<T, AppError>;
