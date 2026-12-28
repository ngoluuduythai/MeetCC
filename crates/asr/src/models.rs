//! `HuggingFace` model cache for `TinyASR` (`TelegramMessenger/TinyASR`).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::error::AsrError;

const HF_BASE: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";

/// Known model family files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelId(String);

impl ModelId {
    /// Default multilingual English/Russian/Ukrainian family.
    #[must_use]
    pub fn en_ru_uk() -> Self {
        Self("en-ru-uk".into())
    }

    /// Vietnamese family.
    #[must_use]
    pub fn vi() -> Self {
        Self("vi".into())
    }

    /// Parse a family stem such as `en-ru-uk` or `vi`.
    #[must_use]
    pub fn parse(stem: &str) -> Self {
        Self(stem.trim().trim_end_matches(".tzf.gz").to_string())
    }

    /// File stem.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn gz_name(&self) -> String {
        format!("{}.tzf.gz", self.0)
    }
}

/// On-disk cache of decompressed `TinyASR` assets.
#[derive(Clone, Debug)]
pub struct ModelCache {
    root: PathBuf,
}

impl ModelCache {
    /// Cache rooted at `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Cache directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Path to the decompressed `.tzf` recognizer.
    #[must_use]
    pub fn asr_path(&self, id: &ModelId) -> PathBuf {
        self.root.join(format!("{}.tzf", id.as_str()))
    }

    /// Path to Silero VAD.
    #[must_use]
    pub fn vad_path(&self) -> PathBuf {
        self.root.join("silero_vad.onnx")
    }

    /// Path to tinylid.
    #[must_use]
    pub fn lid_path(&self) -> PathBuf {
        self.root.join("tinylid.bin")
    }

    /// True when ASR, VAD, and LID files exist.
    #[must_use]
    pub fn is_ready(&self, id: &ModelId) -> bool {
        self.asr_path(id).is_file() && self.vad_path().is_file() && self.lid_path().is_file()
    }

    /// Download and decompress the family model plus VAD and tinylid.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError::Download`] when the network or gzip decoding fails.
    pub async fn download(&self, id: &ModelId) -> Result<(), AsrError> {
        fs::create_dir_all(&self.root).map_err(|err| AsrError::Io(err.to_string()))?;
        self.fetch_gz(&id.gz_name(), &self.asr_path(id)).await?;
        self.fetch_gz("silero_vad.onnx.gz", &self.vad_path())
            .await?;
        self.fetch_gz("tinylid.bin.gz", &self.lid_path()).await?;
        Ok(())
    }

    /// Download the family model when any required cache file is missing.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when the download or cache write fails.
    pub async fn ensure(&self, id: &ModelId) -> Result<(), AsrError> {
        if self.is_ready(id) {
            return Ok(());
        }
        tracing::info!("TinyASR model `{}` is missing; downloading", id.as_str());
        self.download(id).await
    }

    /// Blocking [`Self::ensure`] for sync call sites.
    ///
    /// # Errors
    ///
    /// Returns [`AsrError`] when the download or cache write fails.
    pub fn ensure_blocking(&self, id: &ModelId) -> Result<(), AsrError> {
        if self.is_ready(id) {
            return Ok(());
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            return tokio::task::block_in_place(|| handle.block_on(self.ensure(id)));
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| AsrError::Download(err.to_string()))?;
        runtime.block_on(self.ensure(id))
    }

    async fn fetch_gz(&self, remote_name: &str, dest: &Path) -> Result<(), AsrError> {
        if dest.is_file() {
            return Ok(());
        }
        let url = format!("{HF_BASE}/{remote_name}");
        tracing::info!("downloading {url}");
        let bytes = reqwest::get(&url)
            .await
            .map_err(|err| AsrError::Download(err.to_string()))?
            .error_for_status()
            .map_err(|err| AsrError::Download(err.to_string()))?
            .bytes()
            .await
            .map_err(|err| AsrError::Download(err.to_string()))?;
        let decoded = gunzip_bytes(&bytes)?;
        fs::write(dest, decoded).map_err(|err| AsrError::Io(err.to_string()))?;
        Ok(())
    }
}

/// Decompress a gzip buffer.
///
/// # Errors
///
/// Returns [`AsrError::Download`] when the bytes are not valid gzip.
pub fn gunzip_bytes(bytes: &[u8]) -> Result<Vec<u8>, AsrError> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|err| AsrError::Download(err.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{gunzip_bytes, ModelId};
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn model_id_strips_suffix() {
        assert_eq!(ModelId::parse("en-ru-uk.tzf.gz").as_str(), "en-ru-uk");
        assert_eq!(ModelId::vi().as_str(), "vi");
    }

    #[test]
    fn gunzip_round_trip() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"tinyasr").expect("gzip write");
        let gz = encoder.finish().expect("gzip finish");
        let plain = gunzip_bytes(&gz).expect("gunzip");
        assert_eq!(plain, b"tinyasr");
    }

    #[tokio::test]
    async fn ensure_skips_download_when_cache_is_ready() {
        let root = std::env::temp_dir().join(format!(
            "meetcc-model-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("temp cache");
        let cache = super::ModelCache::new(&root);
        let id = ModelId::en_ru_uk();
        std::fs::write(cache.asr_path(&id), b"asr").expect("asr");
        std::fs::write(cache.vad_path(), b"vad").expect("vad");
        std::fs::write(cache.lid_path(), b"lid").expect("lid");
        cache.ensure(&id).await.expect("ready cache skips download");
        cache
            .ensure_blocking(&id)
            .expect("blocking ensure skips download");
        let _ = std::fs::remove_dir_all(&root);
    }
}
