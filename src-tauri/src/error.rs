use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub message: String,
    pub log: String,
    #[serde(default)]
    pub cancelled: bool,
}

impl ApiError {
    pub fn new(message: impl Into<String>, log: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            log: log.into(),
            cancelled: false,
        }
    }

    pub fn msg(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            log: message.clone(),
            message,
            cancelled: false,
        }
    }

    pub fn cancelled(log: impl Into<String>) -> Self {
        Self {
            message: "Download cancelled.".into(),
            log: log.into(),
            cancelled: true,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<std::io::Error> for ApiError {
    fn from(value: std::io::Error) -> Self {
        Self::msg(value.to_string())
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(value: reqwest::Error) -> Self {
        Self::msg(format!("Network error: {value}"))
    }
}
