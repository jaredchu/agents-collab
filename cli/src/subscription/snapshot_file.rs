//! Snapshot I/O relative to a pinned, private directory descriptor.

use rustix::fs::{AtFlags, CWD, Mode, OFlags, openat, renameat, unlinkat};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const FILE: OFlags = OFlags::NOFOLLOW
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOCTTY)
    .union(OFlags::CLOEXEC);
const PRIVATE: Mode = Mode::RUSR.union(Mode::WUSR);

pub(super) struct SnapshotFile {
    directory: File,
    name: OsString,
}

impl SnapshotFile {
    pub(super) fn pin(path: &Path, expected: Option<&str>) -> io::Result<Self> {
        let name = path
            .file_name()
            .ok_or_else(|| denied("expected a snapshot filename"))?;
        let parent = path
            .parent()
            .ok_or_else(|| denied("expected a snapshot directory"))?;
        let root = if parent.is_absolute() { "/" } else { "." };
        let mut fd = openat(CWD, root, DIRECTORY, Mode::empty())?;
        for component in parent.components() {
            match component {
                Component::Normal(name) => fd = openat(&fd, name, DIRECTORY, Mode::empty())?,
                Component::RootDir | Component::CurDir => {}
                _ => return Err(denied("invalid snapshot directory component")),
            }
        }
        let directory = File::from(fd);
        let meta = directory.metadata()?;
        if !meta.is_dir() || !is_private(&meta) {
            return Err(denied(
                "Claude quota snapshot directory must be owner-private",
            ));
        }
        if let Some(expected) = expected
            && expected != format!("{}:{}", meta.dev(), meta.ino())
        {
            return Err(denied(
                "Claude quota snapshot directory differs from the launch plan",
            ));
        }
        Ok(Self {
            directory,
            name: name.into(),
        })
    }

    pub(super) fn lock(&self) -> io::Result<File> {
        self.open_lock(".lock")
    }

    pub(super) fn refresh_lock(&self) -> io::Result<File> {
        self.open_lock(".refresh.lock")
    }

    fn open_lock(&self, suffix: &str) -> io::Result<File> {
        let mut name = self.name.clone();
        name.push(suffix);
        // macOS can return ENOENT when two writers use nonexclusive CREATE.
        // Only one writer creates the file; the others open that same lock.
        match self.open(&name, OFlags::RDWR) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => return result,
        }
        match self.open(&name, OFlags::RDWR | OFlags::CREATE | OFlags::EXCL) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                self.open(&name, OFlags::RDWR)
            }
            result => result,
        }
    }

    pub(super) fn read(&self) -> io::Result<File> {
        self.open(&self.name, OFlags::RDONLY)
    }

    fn open(&self, name: &OsString, flags: OFlags) -> io::Result<File> {
        let file = File::from(openat(&self.directory, name, flags | FILE, PRIVATE)?);
        let meta = file.metadata()?;
        if !meta.is_file() || !is_private(&meta) {
            return Err(denied("Claude quota snapshot files must be owner-private"));
        }
        Ok(file)
    }

    pub(super) fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|_| io::Error::other("could not name temporary snapshot"))?;
        let temp = format!(".agents-collab-quota-{}", hex::encode(random));
        let mut file = File::from(openat(
            &self.directory,
            temp.as_str(),
            FILE | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
            PRIVATE,
        )?);
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            renameat(&self.directory, temp.as_str(), &self.directory, &self.name)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = unlinkat(&self.directory, temp.as_str(), AtFlags::empty());
        }
        result
    }
}

fn is_private(metadata: &std::fs::Metadata) -> bool {
    metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o077 == 0
}

fn denied(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, sync::Barrier, thread};

    #[test]
    fn concurrent_first_open_uses_one_private_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();

        // Use a fresh lock for each round to exercise simultaneous creation.
        for round in 0..32 {
            let snapshot =
                SnapshotFile::pin(&path.join(format!("quota-{round}.json")), None).unwrap();
            let start = Barrier::new(4);
            thread::scope(|scope| {
                let workers: Vec<_> = (0..4)
                    .map(|_| {
                        scope.spawn(|| {
                            start.wait();
                            snapshot.lock().expect("open a fresh shared lock file")
                        })
                    })
                    .collect();
                let files: Vec<_> = workers
                    .into_iter()
                    .map(|worker| worker.join().unwrap())
                    .collect();
                let lock = files[0].metadata().unwrap();
                assert!(lock.is_file() && is_private(&lock));
                for file in &files[1..] {
                    let other = file.metadata().unwrap();
                    assert_eq!((other.dev(), other.ino()), (lock.dev(), lock.ino()));
                }
            });
        }
    }
}
