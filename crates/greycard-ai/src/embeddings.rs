//! An image encoder's answer kept on disk, by the print of the base it
//! was made on: an experiment, used by nothing in the editor.
//!
//! SAM 2.1's embedding and SAM 3's encoding are kept in memory for the
//! base develop in hand and for no longer, so the first prompt after a
//! restart, or after another frame was open, loads the encoder and runs
//! it again. Here they are written beside the masks as their floats, a
//! file a model and a print (`<model>-<print>.emb`), and read back
//! under the same pair alone: the model's id and its files' hashes are
//! in the name, so another export's file is not read, and the print is
//! the caller's name for what the model saw (the engine's
//! `mask_base::print` and the retouch's, as the rasters are named).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::registry::Model;

/// What a file starts with: its kind and its layout's version.
const MAGIC: &[u8; 8] = b"gcemb\0\0\x01";

pub struct Embeddings {
    dir: PathBuf,
}

impl Embeddings {
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The file `model`'s answer for the base `print` is kept in.
    pub fn path(&self, model: &Model, print: u64) -> PathBuf {
        // FNV-1a over the model's id and its files' hashes.
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |s: &str| {
            for b in s.bytes().chain([0]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        eat(model.id);
        for f in model.files {
            eat(f.sha256);
        }
        self.dir
            .join(format!("{}-{h:016x}-{print:016x}.emb", model.id))
    }

    /// Write `floats` (an embedding's bytes) for `model` and `print`:
    /// to a file beside its place, then moved there, so a reader sees
    /// all of it or none.
    pub fn write(&self, model: &Model, print: u64, floats: &[u8]) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(model, print);
        let part = path.with_extension(format!("part{}", std::process::id()));
        let mut file = std::fs::File::create(&part)?;
        file.write_all(MAGIC)?;
        file.write_all(&(floats.len() as u64).to_le_bytes())?;
        file.write_all(floats)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, &path)?;
        Ok(path)
    }

    /// The bytes written for `model` and `print`; none where there is
    /// no file, or one cut short.
    pub fn read(&self, model: &Model, print: u64) -> Option<Vec<u8>> {
        read_file(&self.path(model, print))
    }
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    let (head, floats) = bytes.split_at_checked(16)?;
    if &head[..8] != MAGIC {
        return None;
    }
    let len = u64::from_le_bytes(head[8..].try_into().ok()?);
    (floats.len() as u64 == len).then(|| floats.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_under_its_model_and_print_alone() {
        let dir = std::env::temp_dir().join(format!("greycard-emb-{}", std::process::id()));
        let kept = Embeddings::at(&dir);
        let floats: Vec<u8> = (0..4096u32)
            .flat_map(|v| (v as f32).to_le_bytes())
            .collect();
        let path = kept.write(&crate::registry::SAM, 7, &floats).unwrap();
        assert_eq!(kept.read(&crate::registry::SAM, 7), Some(floats.clone()));
        assert_eq!(kept.read(&crate::registry::SAM, 8), None);
        assert_eq!(kept.read(&crate::registry::SAM3, 7), None);
        // A file cut short is not an embedding.
        std::fs::write(&path, &std::fs::read(&path).unwrap()[..100]).unwrap();
        assert_eq!(kept.read(&crate::registry::SAM, 7), None);
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
