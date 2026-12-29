//! Small JSON files of ours. A write either happens whole or not at all.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Several times the largest of them, the items.
const LARGEST: u64 = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("not what we wrote: {0}")]
    Json(#[from] serde_json::Error),
    #[error("too large to be ours")]
    TooLarge,
}

/// Reads a JSON file. Returns None if there is no such file.
pub fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, FileError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut json = Vec::new();
    // One byte more tells that there is more.
    file.take(LARGEST + 1).read_to_end(&mut json)?;
    if json.len() as u64 > LARGEST {
        return Err(FileError::TooLarge);
    }
    Ok(Some(serde_json::from_slice(&json)?))
}

pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), FileError> {
    let json = serde_json::to_vec_pretty(value)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(&json)?;
    // On the disk before its name is: else a power cut may leave an empty file in place of the old one.
    file.sync_all()?;
    drop(file);
    // Replaces the old one in one step, on Windows too.
    fs::rename(&new, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_too_large_is_not_read() {
        let name = format!("rumterm-test-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        // Good JSON but for its size.
        let mut json = b"1".to_vec();
        json.resize(LARGEST as usize, b' ');
        fs::write(&path, &json).unwrap();
        let largest = read::<u8>(&path);
        json.push(b' ');
        fs::write(&path, &json).unwrap();
        let larger = read::<u8>(&path);
        fs::remove_file(&path).unwrap();
        assert!(matches!(largest, Ok(Some(1))));
        assert!(matches!(larger, Err(FileError::TooLarge)));
    }
}
