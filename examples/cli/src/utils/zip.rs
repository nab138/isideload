use std::{
    fs::{self, File},
    io::{self, BufWriter},
    path::Path,
};

use rootcause::{option_ext::OptionExt, prelude::*};
use walkdir::WalkDir;
use zip::{ZipWriter, write::SimpleFileOptions};

pub fn zip_dir(root: &Path, output_path: &Path) -> Result<(), Report> {
    if !root.is_dir() {
        bail!("Source path is not a directory: {}", root.display());
    }

    let parent = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = output_path.file_name().ok_or_report().context(format!(
        "No file name on output path: {}",
        output_path.display(),
    ))?;
    let temp_path = parent.join(format!(".{}.tmp", file_name.to_string_lossy()));

    let result = (|| -> Result<(), Report> {
        let file = File::create(&temp_path).context("Failed to create temporary IPA file")?;
        let mut writer = ZipWriter::new(BufWriter::new(file));

        let walkdir = WalkDir::new(root).min_depth(1).sort_by_file_name();

        for entry_result in walkdir {
            let entry = entry_result.context(format!(
                "Error while traversing directory {}",
                root.display()
            ))?;
            let path = entry.path();
            let relative = path.strip_prefix(root).context(format!(
                "Failed to make {} relative to {}",
                path.display(),
                root.display()
            ))?;
            let name = relative.to_string_lossy().replace('\\', "/");

            let metadata = entry
                .metadata()
                .context(format!("Failed to read metadata for {}", path.display()))?;
            let file_type = entry.file_type();

            let mut options =
                SimpleFileOptions::default().large_file(metadata.len() >= u32::MAX as u64);
            #[cfg(unix)]
            {
                use walkdir::os::unix::PermissionsExt;
                options = options.unix_permissions(metadata.permissions().mode());
            }

            if file_type.is_symlink() {
                let target = fs::read_link(path).context(format!(
                    "Failed to read symlink target for {}",
                    path.display()
                ))?;
                let target = target.to_string_lossy().replace('\\', "/");
                writer
                    .add_symlink(name.as_str(), target, options)
                    .context(format!("Failed to add symlink {name}"))?;
            } else if file_type.is_dir() {
                writer
                    .add_directory(name.as_str(), options)
                    .context(format!("Failed to add directory {name}"))?;
            } else if file_type.is_file() {
                writer
                    .start_file(name.as_str(), options)
                    .context(format!("Failed to add file {name}"))?;
                let mut source =
                    File::open(path).context(format!("Failed to open {}", path.display()))?;
                io::copy(&mut source, &mut writer).context(format!("Failed to write {name}"))?;
            }
        }

        writer.finish()?.into_inner()?.sync_all()?;

        Ok(())
    })();

    if let Err(err) = result {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&temp_path, output_path) {
        let _ = fs::remove_file(&temp_path);
        bail!(
            "Failed to replace {} with signed zip file: {err}",
            output_path.display()
        );
    }

    Ok(())
}
