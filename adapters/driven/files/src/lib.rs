//! Pictures as plain files in one folder, the saved choices in a small one, and
//! the public site's example books in another.

mod choices;
mod examples;

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::PathBuf,
};

use domain::{Image, PictureName};
use ports::driven::{PictureStore, PortError, PortResult};

pub use choices::ChoiceFile;
pub use examples::ExampleFolder;

pub struct PictureFolder {
    root: PathBuf,
}

impl PictureFolder {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Finds a free name and creates the file, so nothing is ever overwritten.
    fn create(&self, hint: &str, extension: &str) -> PortResult<(PictureName, File)> {
        let saving = |e: std::io::Error| PortError::new("saving a picture", e);
        for copy in 1_u32.. {
            let name = if copy == 1 {
                format!("{hint}.{extension}")
            } else {
                format!("{hint}-{copy}.{extension}")
            };
            let name =
                PictureName::parse(&name).map_err(|e| PortError::new("saving a picture", e))?;
            let path = self.root.join(name.as_str());
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder).map_err(saving)?;
            }
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((name, file)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(saving(e)),
            }
        }
        unreachable!("some number is free")
    }
}

impl PictureStore for PictureFolder {
    fn save(&self, hint: &str, image: &Image) -> PortResult<PictureName> {
        let (name, mut file) = self.create(hint, image.format.extension())?;
        file.write_all(&image.bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| PortError::new("saving a picture", e))?;
        Ok(name)
    }

    fn load(&self, name: &PictureName) -> PortResult<Image> {
        let bytes = fs::read(self.root.join(name.as_str()))
            .map_err(|e| PortError::new(&format!("opening picture {name}"), e))?;
        Image::from_bytes(bytes)
            .ok_or_else(|| PortError::new(&format!("opening picture {name}"), "not a picture"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meets_the_contract() {
        let dir = tempfile::tempdir().unwrap();
        ports::contract::picture_store(&PictureFolder::new(dir.path().to_owned()));
    }
}
