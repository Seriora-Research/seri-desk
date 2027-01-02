use thiserror::Error;

#[derive(Debug, Error)]
pub enum OsError {
    #[error("invalid watcher configuration: {0}")]
    InvalidConfig(String),
    #[error("filesystem watcher error: {0}")]
    FsWatch(String),
    #[error("invalid MAC address: {0}")]
    InvalidMac(String),
    #[error("Wake-on-LAN error: {0}")]
    Wol(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
