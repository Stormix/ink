use std::{fs, path::Path};

/// The immutable snapshot becomes visible only when the index is atomically replaced.
pub(crate) fn publish<E>(
    path: &Path,
    snapshot: &[u8],
    index: &[u8],
    write: impl Fn(&Path, &[u8]) -> Result<(), E>,
) -> Result<(), E> {
    write(path, snapshot)?;
    if let Err(error) = write(&path.with_file_name("index.json"), index) {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}
