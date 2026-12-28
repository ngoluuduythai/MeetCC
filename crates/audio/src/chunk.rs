//! Accumulate samples into fixed-size streaming chunks.

/// Splits a sample stream into chunks of `chunk_len` samples.
#[derive(Debug)]
pub struct Chunker {
    chunk_len: usize,
    pending: Vec<f32>,
}

impl Chunker {
    /// Create a chunker. `chunk_len` of 0 is treated as 1.
    #[must_use]
    pub fn new(chunk_len: usize) -> Self {
        Self {
            chunk_len: chunk_len.max(1),
            pending: Vec::new(),
        }
    }

    /// Push samples and return every completed chunk.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.pending.extend_from_slice(samples);
        let mut chunks = Vec::new();
        while self.pending.len() >= self.chunk_len {
            let chunk: Vec<f32> = self.pending.drain(..self.chunk_len).collect();
            chunks.push(chunk);
        }
        chunks
    }

    /// Remaining samples that did not fill a chunk.
    #[must_use]
    pub fn flush(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::Chunker;

    #[test]
    fn emits_full_chunks_and_keeps_remainder() {
        let mut chunker = Chunker::new(4);
        let chunks = chunker.push(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(chunks, vec![vec![1.0, 2.0, 3.0, 4.0]]);
        assert_eq!(chunker.flush(), vec![5.0]);
    }
}
