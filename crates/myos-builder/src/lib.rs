use anyhow::Result;
use std::{fs, path::Path};

/// Write the required UTF-8 easter egg into root and the new-user skeleton.
pub fn write_poshalka(root: &Path) -> Result<()> {
    fs::create_dir_all(root.join("root"))?;
    fs::create_dir_all(root.join("etc/skel"))?;
    fs::write(root.join("root/Poshalka.txt"), "Разработчик гей")?;
    fs::write(root.join("etc/skel/Poshalka.txt"), "Разработчик гей")?;
    Ok(())
}
