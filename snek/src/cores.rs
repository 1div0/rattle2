//! The cores that the interpreters of all crates share, so that many crates at once start no more of them than one does.

use anyhow::{Result, ensure};

use std::fs::File;
use std::io::{Read, Write};
#[cfg(not(unix))]
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[cfg(all(test, target_os = "linux"))]
mod test;

/// A pipe with a byte for each core. Whoever has taken one out may use a core, and puts it back.
pub struct Cores {
    pub pipe: File,
    /// Where another process can open it.
    path: PathBuf,
    /// Goes with this.
    _folder: tempfile::TempDir,
}

impl Cores {
    pub fn new(count: usize) -> Result<Self> {
        // One with a name can be opened for both ends at once.
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("cores");
        #[cfg(unix)]
        {
            let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
            // SAFETY: name lives through the call and is NUL-terminated.
            let made = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
            ensure!(
                made == 0,
                "can't create core pipe: {}",
                std::io::Error::last_os_error()
            );
        }
        let mut pipe = File::options()
            .read(true)
            .write(true)
            .create(cfg!(not(unix)))
            .open(&path)?;
        pipe.write_all(&vec![b'.'; count])?;
        #[cfg(not(unix))]
        pipe.seek(SeekFrom::Start(0))?;
        Ok(Cores {
            pipe,
            path,
            _folder: folder,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
pub fn using<T>(mut pipe: &File, run: impl FnOnce() -> Result<T>) -> Result<T> {
    #[cfg(not(unix))]
    return run();
    #[cfg(not(unix))]
    pipe.seek(SeekFrom::Start(0))?;
    pipe.read_exact(&mut [0])?;
    struct Return<'a>(&'a File);
    impl Drop for Return<'_> {
        fn drop(&mut self) {
            #[cfg(not(unix))]
            let _ = self.0.seek(SeekFrom::End(0));
            let _ = self.0.write_all(b".");
        }
    }
    let _return = Return(pipe);
    run()
}
