pub mod local_whisper;
pub mod remote;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptionOutput {
    pub text: String,
    pub detected_language: Option<String>,
}
