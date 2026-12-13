use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    fs::File,
    io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(crate) fn archive(paths: Vec<String>) -> Result<PathBuf> {
    let first = paths.first().context("No files selected")?;
    let directory = Path::new(first)
        .parent()
        .context("Cannot find the destination folder")?;
    ensure!(
        directory.is_absolute(),
        "Destination folder must be absolute"
    );
    let mut temporary = NamedTempFile::new_in(directory)?;
    let mut writer = ZipWriter::new(temporary.as_file_mut());
    let mut used_names = HashSet::new();
    for name in &paths {
        let path = Path::new(name);
        ensure!(path.is_absolute(), "Selected path must be absolute");
        let mut file = File::open(path)?;
        let info = file.metadata()?;
        ensure!(info.is_file(), "Only individual files can be archived");
        let name = unique_name(path, &mut used_names)?;
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(3))
            .large_file(info.len() >= 0xffff_ffff - 65536);
        writer.start_file(name, options)?;
        io::copy(&mut file, &mut writer)?;
    }
    writer.finish()?.sync_all()?;

    for number in 1..=1000 {
        let name = if number == 1 {
            "Pillfer.zip".to_owned()
        } else {
            format!("Pillfer ({number}).zip")
        };
        let destination = directory.join(name);
        match temporary.persist_noclobber(&destination) {
            Ok(_) => return Ok(destination),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                temporary = error.file;
            }
            Err(error) => return Err(error.error.into()),
        }
    }
    anyhow::bail!("No available archive name")
}

fn unique_name(path: &Path, used: &mut HashSet<String>) -> Result<String> {
    let original = path
        .file_name()
        .and_then(|x| x.to_str())
        .context("Invalid file name")?;
    ensure!(
        !original.contains(['/', '\\', ':']),
        "Invalid archive member name"
    );
    if used.insert(original.to_lowercase()) {
        return Ok(original.to_owned());
    }
    let stem = path
        .file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or(original);
    let suffix = path
        .extension()
        .and_then(|x| x.to_str())
        .map_or(String::new(), |x| format!(".{x}"));
    for number in 2..=1000 {
        let name = format!("{stem} ({number}){suffix}");
        if used.insert(name.to_lowercase()) {
            return Ok(name);
        }
    }
    anyhow::bail!("Too many duplicate archive member names")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn archive_keeps_duplicate_names_and_existing_outputs() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let root = workspace.path();
        let other = root.join("other");
        std::fs::create_dir(&other)?;
        let files = [root.join("ghi chu.txt"), other.join("GHI CHU.txt")];
        std::fs::write(&files[0], b"one")?;
        std::fs::write(&files[1], b"two")?;
        std::fs::write(root.join("Pillfer.zip"), b"existing")?;
        let output = archive(
            files
                .iter()
                .map(|file| file.display().to_string())
                .collect(),
        )?;
        assert_eq!(output, root.join("Pillfer (2).zip"));
        let mut reader = zip::ZipArchive::new(File::open(output)?)?;
        assert_eq!(reader.len(), 2);
        for (name, expected) in [("ghi chu.txt", "one"), ("GHI CHU (2).txt", "two")] {
            let mut contents = String::new();
            reader.by_name(name)?.read_to_string(&mut contents)?;
            assert_eq!(contents, expected);
        }
        assert_eq!(std::fs::read(root.join("Pillfer.zip"))?, b"existing");
        assert_eq!(std::fs::read(&files[0])?, b"one");
        assert_eq!(std::fs::read(&files[1])?, b"two");
        Ok(())
    }

    #[test]
    fn missing_input_leaves_no_archive_or_partial_file() -> Result<()> {
        let workspace = tempfile::tempdir()?;
        let first = workspace.path().join("one.txt");
        std::fs::write(&first, b"one")?;
        let missing = workspace.path().join("missing.txt");
        assert!(
            archive(vec![
                first.display().to_string(),
                missing.display().to_string()
            ])
            .is_err()
        );
        assert_eq!(std::fs::read_dir(workspace.path())?.count(), 1);
        Ok(())
    }
}
