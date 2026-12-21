//! Vision: the projectors, encoders and video storyboards live in the inference engine. The harness adds the
//! soundtrack transcript, which needs its voice models.

pub use inference_engine::vision::*;

pub mod watch {
    pub use inference_engine::vision::watch::*;

    /// The clip's speech as timed lines through Cascade's transcription (a local or provider model); empty when the
    /// clip has no sound or nothing can transcribe.
    pub async fn transcript(workspace: &std::path::Path, data: Vec<u8>, extension: Option<String>) -> Vec<Line> {
        transcript_with(data, extension, |clip| crate::voice::transcribe(workspace, clip, "audio/wav")).await
    }
}
