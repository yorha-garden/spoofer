//! Temporary library metadata for Phoenix's local Steam folder scan.
//! Never merge with an existing Steam directory or recursively delete one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Library {
    dirs: Vec<(PathBuf, u64)>,
    files: Vec<(PathBuf, u64, String)>,
}

impl Library {
    pub fn open(library: &Path, id: u32) -> Result<Self, String> {
        let home = std::env::var_os("HOME").ok_or("Steam detection needs a home directory")?;
        let root = PathBuf::from(home).join("Library/Application Support/Steam");
        Self::create(&root, library, id).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => {
                "Steam metadata already exists. Stop any other Steam ID stand-in. YoRHa won't modify an existing Steam folder."
                    .into()
            }
            _ => format!("Cannot prepare temporary Steam metadata: {e}"),
        })
    }

    fn create(root: &Path, library: &Path, id: u32) -> io::Result<Self> {
        let path = library.to_str().filter(|s| !s.contains(['"', '\\', '\n', '\r'])).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "library path cannot be represented in a Steam manifest")
        })?;
        let mut lease = Self::default();
        for dir in [root.to_owned(), root.join("config"), root.join("steamapps")] {
            fs::create_dir(&dir)?;
            let inode = dir.symlink_metadata()?.ino();
            lease.dirs.push((dir, inode));
        }
        let manifest = format!("\"AppState\"\n{{\n\t\"appid\" \"{id}\"\n\t\"installdir\" \"yorha{id}\"\n}}\n");
        lease.write(library.join(format!("steamapps/appmanifest_{id}.acf")), manifest)?;
        let folders = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\" \"{path}\"\n\t\t\"apps\" {{ \"{id}\" \"0\" }}\n\t}}\n}}\n"
        );
        lease.write(root.join("config/libraryfolders.vdf"), folders.clone())?;
        lease.write(root.join("steamapps/libraryfolders.vdf"), folders)?;
        Ok(lease)
    }

    fn write(&mut self, path: PathBuf, data: String) -> io::Result<()> {
        let mut file = File::create_new(&path)?;
        let inode = file.metadata()?.ino();
        if let Err(e) = file.write_all(data.as_bytes()) {
            let _ = fs::remove_file(path);
            return Err(e);
        }
        self.files.push((path, inode, data));
        Ok(())
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        for (path, inode, data) in self.files.iter().rev() {
            if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.ino() == *inode && m.len() == data.len() as u64)
                && fs::read(path).is_ok_and(|bytes| bytes == data.as_bytes())
            {
                let _ = fs::remove_file(path);
            }
        }
        for (dir, inode) in self.dirs.iter().rev() {
            if dir.symlink_metadata().is_ok_and(|m| m.is_dir() && m.ino() == *inode) {
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_is_exclusive_and_cleans_up_only_its_own_files() {
        let library = std::env::temp_dir().join(format!("yorha-library-{}", std::process::id()));
        fs::create_dir(&library).unwrap();
        fs::create_dir(library.join("steamapps")).unwrap();
        let root = library.join("Steam");
        let manifest = library.join("steamapps/appmanifest_2483190.acf");
        fs::write(&manifest, "existing").unwrap();
        assert!(Library::create(&root, &library, 2483190).is_err());
        assert!(!root.exists());
        assert_eq!(fs::read_to_string(&manifest).unwrap(), "existing");
        fs::remove_file(&manifest).unwrap();
        let active = Library::create(&root, &library, 2483190).unwrap();
        assert!(Library::create(&root, &library, 123).is_err());
        let config = root.join("config/libraryfolders.vdf");
        assert!(fs::read_to_string(&config).unwrap().contains(library.to_str().unwrap()));
        assert!(fs::read_to_string(&manifest).unwrap().contains("yorha2483190"));
        fs::write(&config, "external change").unwrap();
        drop(active);
        assert!(!manifest.exists());
        assert!(!root.join("steamapps").exists());
        assert_eq!(fs::read_to_string(&config).unwrap(), "external change");
        fs::remove_dir_all(library).unwrap();
    }
}
