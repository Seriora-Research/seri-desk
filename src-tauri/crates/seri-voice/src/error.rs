use thiserror::Error;

use crate::types::VoiceErrorCode;

#[derive(Debug, Error)]
pub enum VoiceError {
    #[error("{0}")]
    PermissionDenied(String),

    #[error("{0}")]
    NoInputDevice(String),

    #[error("{0}")]
    DeviceDisconnected(String),

    #[error("{0}")]
    AlreadyActive(String),

    #[error("{0}")]
    NotRecording(String),

    #[error("{0}")]
    ModelNotInstalled(String),

    #[error("{0}")]
    MissingApiKey(String),

    #[error("{0}")]
    InvalidEndpoint(String),

    #[error("{0}")]
    NetworkError(String),

    #[error("{0}")]
    ProviderError(String),

    #[error("{0}")]
    Cancelled(String),

    #[error("{0}")]
    Internal(String),
}

impl VoiceError {
    pub fn permission_denied(msg: impl Into<String>) -> Self {
        Self::PermissionDenied(msg.into())
    }

    pub fn no_input_device(msg: impl Into<String>) -> Self {
        Self::NoInputDevice(msg.into())
    }

    pub fn device_disconnected(msg: impl Into<String>) -> Self {
        Self::DeviceDisconnected(msg.into())
    }

    pub fn already_active(msg: impl Into<String>) -> Self {
        Self::AlreadyActive(msg.into())
    }

    pub fn not_recording(msg: impl Into<String>) -> Self {
        Self::NotRecording(msg.into())
    }

    pub fn model_not_installed(msg: impl Into<String>) -> Self {
        Self::ModelNotInstalled(msg.into())
    }

    pub fn missing_api_key(msg: impl Into<String>) -> Self {
        Self::MissingApiKey(msg.into())
    }

    pub fn invalid_endpoint(msg: impl Into<String>) -> Self {
        Self::InvalidEndpoint(msg.into())
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self::NetworkError(msg.into())
    }

    pub fn provider(msg: impl Into<String>) -> Self {
        Self::ProviderError(msg.into())
    }

    pub fn cancelled() -> Self {
        Self::Cancelled("Voice operation was cancelled.".to_string())
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }

    pub fn code(&self) -> VoiceErrorCode {
        match self {
            Self::PermissionDenied(_) => VoiceErrorCode::PermissionDenied,
            Self::NoInputDevice(_) => VoiceErrorCode::NoInputDevice,
            Self::DeviceDisconnected(_) => VoiceErrorCode::DeviceDisconnected,
            Self::AlreadyActive(_) => VoiceErrorCode::AlreadyActive,
            Self::NotRecording(_) => VoiceErrorCode::NotRecording,
            Self::ModelNotInstalled(_) => VoiceErrorCode::ModelNotInstalled,
            Self::MissingApiKey(_) => VoiceErrorCode::MissingApiKey,
            Self::InvalidEndpoint(_) => VoiceErrorCode::InvalidEndpoint,
            Self::NetworkError(_) => VoiceErrorCode::NetworkError,
            Self::ProviderError(_) => VoiceErrorCode::ProviderError,
            Self::Cancelled(_) => VoiceErrorCode::Cancelled,
            Self::Internal(_) => VoiceErrorCode::Internal,
        }
    }
}
