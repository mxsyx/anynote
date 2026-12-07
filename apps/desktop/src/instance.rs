use interprocess::local_socket::GenericFilePath;
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub enum Instance {
    Primary(InstanceGuard, async_channel::Receiver<Vec<PathBuf>>),
    Activated,
}

pub struct InstanceGuard {
    _lock: File,
    name: Name<'static>,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

fn socket_name(directory: &Path) -> io::Result<Name<'static>> {
    directory
        .join("desktop.instance.sock")
        .to_fs_name::<GenericFilePath>()
        .map(Name::into_owned)
}

pub fn acquire(directory: &Path) -> io::Result<Instance> {
    acquire_with_files(directory, &[])
}

const MAX_OPEN_BYTES: usize = 64 * 1024;

fn read_activation(stream: &mut Stream, bytes: &mut [u8], stopping: &AtomicBool) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut offset = 0;
    while offset < bytes.len() {
        if stopping.load(Ordering::Acquire) || Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "activation timed out",
            ));
        }
        match stream.read(&mut bytes[offset..]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(count) => offset += count,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub fn acquire_with_files(directory: &Path, files: &[PathBuf]) -> io::Result<Instance> {
    let message = serde_json::to_vec(files)?;
    if message.len() > MAX_OPEN_BYTES || files.len() > 128 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many files to open",
        ));
    }
    fs::create_dir_all(directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
    }
    let directory = fs::canonicalize(directory)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("desktop.instance.lock"))?;
    let name = socket_name(&directory)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            // The owner may still be between acquiring its lock and binding its socket.
            for _ in 0..50 {
                if let Ok(mut stream) = Stream::connect(name.clone()) {
                    stream.write_all(&(message.len() as u32).to_be_bytes())?;
                    stream.write_all(&message)?;
                    let mut acknowledgement = [0];
                    read_activation(&mut stream, &mut acknowledgement, &AtomicBool::new(false))?;
                    if acknowledgement != [1] {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "activation rejected",
                        ));
                    }
                    return Ok(Instance::Activated);
                }
                thread::sleep(Duration::from_millis(20));
            }
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "running instance did not accept activation",
            ));
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    // Only the lock owner can remove a socket left behind by a killed process.
    #[cfg(unix)]
    match fs::remove_file(directory.join("desktop.instance.sock")) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = ListenerOptions::new().name(name.clone()).create_sync()?;
    let (sender, receiver) = async_channel::bounded(32);
    let stopping = Arc::new(AtomicBool::new(false));
    let worker_stopping = stopping.clone();
    let worker = thread::Builder::new()
        .name("desktop-activation".into())
        .spawn(move || {
            for connection in listener.incoming() {
                if worker_stopping.load(Ordering::Acquire) || connection.is_err() {
                    break;
                }
                let mut stream = connection.unwrap();
                let mut header = [0; 4];
                if read_activation(&mut stream, &mut header, &worker_stopping).is_err() {
                    continue;
                }
                let length = u32::from_be_bytes(header) as usize;
                if length > MAX_OPEN_BYTES {
                    continue;
                }
                let mut bytes = vec![0; length];
                if read_activation(&mut stream, &mut bytes, &worker_stopping).is_err() {
                    continue;
                }
                let Ok(files) = serde_json::from_slice::<Vec<PathBuf>>(&bytes) else {
                    continue;
                };
                if files.len() > 128
                    || files.iter().any(|path| {
                        !path.is_absolute() || crate::file_open::capture_path(path).is_err()
                    })
                {
                    continue;
                }
                if sender.try_send(files).is_ok() {
                    let _ = stream.write_all(&[1]);
                }
            }
        })?;
    Ok(Instance::Primary(
        InstanceGuard {
            _lock: lock,
            name,
            stopping,
            worker: Some(worker),
        },
        receiver,
    ))
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = Stream::connect(self.name.clone());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
