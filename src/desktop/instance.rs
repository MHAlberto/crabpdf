//! Reuse the primary reader for ordinary file launches in the same profile.
use crate::{cli::LaunchOptions, fileops::atomic_write};
use crabpdf_runtime::paths::{AppPaths, config_path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    env, fs,
    fs::File,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_FILES: usize = 32;
const MAX_MESSAGE: usize = 128 * 1024;
const CONNECT_WAIT: Duration = Duration::from_millis(120);
const CONVERSATION_WAIT: Duration = Duration::from_millis(350);

#[cfg(windows)]
type WirePath = Vec<u16>;
#[cfg(unix)]
type WirePath = Vec<u8>;

#[cfg(windows)]
fn encode(path: &Path) -> WirePath {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().collect()
}
#[cfg(unix)]
fn encode(path: &Path) -> WirePath {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}
#[cfg(windows)]
fn decode(units: WirePath) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(&units).into()
}
#[cfg(unix)]
fn decode(units: WirePath) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(units).into()
}

pub enum Launch {
    Independent,
    Forwarded,
    Primary(Owner),
}

#[derive(Clone, Serialize, Deserialize)]
struct Ticket {
    port: u16,
    secret: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Request {
    id: [u8; 32],
    paths: Vec<WirePath>,
}

pub struct Owner {
    ticket: Ticket,
    address: SocketAddr,
    endpoint: PathBuf,
    _lock: File,
    stop: Arc<AtomicBool>,
    listener: Option<TcpListener>,
    worker: Option<JoinHandle<()>>,
}

pub struct Inbox {
    receiver: mpsc::Receiver<Vec<PathBuf>>,
    _owner: Owner,
}

impl Inbox {
    pub(crate) fn next(&self) -> Option<Vec<PathBuf>> {
        self.receiver.try_recv().ok()
    }
}

pub fn prepare(options: &LaunchOptions) -> Launch {
    if options.new_window {
        return Launch::Independent;
    }
    let Some(config) = options.config.clone().or_else(config_path) else {
        return Launch::Independent;
    };
    let paths = AppPaths::from_environment(Some(config.clone()));
    let Ok(executable) = env::current_exe() else {
        return Launch::Independent;
    };
    let result = endpoint_directory().and_then(|directory| {
        choose(
            &directory,
            &scope(&[&executable, &config, &paths.data])?,
            &options.files,
        )
    });
    result.unwrap_or(Launch::Independent)
}

fn endpoint_directory() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(unix)]
    let base = env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"));
    let base = base
        .filter(|directory| directory.is_absolute())
        .ok_or_else(|| io::Error::other("Missing per-user directory"))?;
    fs::create_dir_all(&base)?;
    let directory = base.join("CrabPDF-instances");
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&directory)
    };
    #[cfg(windows)]
    let created = fs::create_dir(&directory);
    match created {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        result => result?,
    }
    let meta = plain(&directory)?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(directory)
}

fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if meta.is_symlink() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(meta)
}

fn scope(paths: &[&Path]) -> io::Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"CrabPDF instance 1");
    for path in paths {
        let absolute = std::path::absolute(if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        })?;
        let canonical = absolute
            .ancestors()
            .find_map(|parent| {
                let tail = absolute.strip_prefix(parent).ok()?;
                let base = fs::canonicalize(parent).ok()?;
                if tail.as_os_str().is_empty() {
                    Some(base)
                } else {
                    Some(base.join(tail))
                }
            })
            .unwrap_or(absolute);
        let units = encode(&canonical);
        hash.update((units.len() as u64).to_le_bytes());
        #[cfg(windows)]
        for unit in units {
            hash.update(unit.to_le_bytes());
        }
        #[cfg(unix)]
        hash.update(units);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn choose(directory: &Path, scope: &str, paths: &[PathBuf]) -> io::Result<Launch> {
    let lock_path = directory.join(format!("{scope}.lock"));
    check_file_if_present(&lock_path)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    let endpoint = directory.join(format!("{scope}.json"));
    if lock.try_lock().is_ok() {
        return primary(lock, endpoint).map(Launch::Primary);
    }
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Ok(Launch::Independent);
    }
    let paths = paths
        .iter()
        .map(|path| std::path::absolute(path).map(|path| encode(&path)))
        .collect::<io::Result<Vec<_>>>()?;
    let message = serde_json::to_vec(&Request {
        id: random()?,
        paths,
    })?;
    if message.len() > MAX_MESSAGE {
        return Ok(Launch::Independent);
    }
    let end = Instant::now() + Duration::from_millis(1300);
    while Instant::now() < end {
        if let Ok(ticket) = read_ticket(&endpoint)
            && forward(&ticket, &message).is_ok()
        {
            return Ok(Launch::Forwarded);
        }
        if lock.try_lock().is_ok() {
            return primary(lock, endpoint).map(Launch::Primary);
        }
        thread::sleep(Duration::from_millis(30));
    }
    Ok(Launch::Independent)
}

fn check_file_if_present(path: &Path) -> io::Result<()> {
    match plain(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn primary(lock: File, endpoint: PathBuf) -> io::Result<Owner> {
    check_file_if_present(&endpoint)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let ticket = Ticket {
        port: address.port(),
        secret: random()?,
    };
    atomic_write(&endpoint, |file| {
        serde_json::to_writer(file, &ticket)?;
        Ok(())
    })?;
    Ok(Owner {
        ticket,
        address,
        endpoint,
        _lock: lock,
        stop: Arc::new(AtomicBool::new(false)),
        listener: Some(listener),
        worker: None,
    })
}

fn read_ticket(path: &Path) -> io::Result<Ticket> {
    if !plain(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = Vec::new();
    File::open(path)?.take(1025).read_to_end(&mut body)?;
    if body.len() > 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&body).map_err(io::Error::other)
}

impl Owner {
    pub fn listen(mut self, repaint: impl Fn() + Send + 'static) -> io::Result<Inbox> {
        let ticket = self.ticket.clone();
        let listener = self.listener.take().ok_or(io::ErrorKind::NotConnected)?;
        let stop = self.stop.clone();
        let (sender, receiver) = mpsc::sync_channel(8);
        self.worker = Some(
            thread::Builder::new()
                .name("crabpdf-open-files".into())
                .spawn(move || {
                    let mut accepted = VecDeque::with_capacity(32);
                    while let Ok((mut stream, _)) = listener.accept() {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        if let Ok((id, paths)) = receive(&ticket, &mut stream) {
                            if accepted.contains(&id) {
                                let _ = stream.write_all(&[1]);
                            } else if sender.try_send(paths).is_ok() {
                                if accepted.len() == 32 {
                                    accepted.pop_front();
                                }
                                accepted.push_back(id);
                                let _ = stream.write_all(&[1]);
                                repaint();
                            }
                        }
                    }
                })?,
        );
        Ok(Inbox {
            receiver,
            _owner: self,
        })
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take()
            && TcpStream::connect_timeout(&self.address, CONNECT_WAIT).is_ok()
        {
            let _ = worker.join();
        }
        let _ = fs::remove_file(&self.endpoint);
    }
}

fn random() -> io::Result<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

fn proof(role: &[u8], secret: &[u8; 32], client: &[u8; 32], server: &[u8; 32]) -> [u8; 32] {
    let mut inner = [0x36; 64];
    let mut outer = [0x5c; 64];
    for (index, byte) in secret.iter().enumerate() {
        inner[index] ^= byte;
        outer[index] ^= byte;
    }
    let message = Sha256::new()
        .chain_update(inner)
        .chain_update(role)
        .chain_update(client)
        .chain_update(server)
        .finalize();
    Sha256::new()
        .chain_update(outer)
        .chain_update(message)
        .finalize()
        .into()
}

fn authenticate(actual: [u8; 32], expected: [u8; 32]) -> io::Result<()> {
    if actual
        .into_iter()
        .zip(expected)
        .fold(0, |diff, (a, b)| diff | (a ^ b))
        != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn read(stream: &mut TcpStream, mut buffer: &mut [u8], end: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        let timeout = end
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?;
        stream.set_read_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        let count = stream.read(buffer)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer = &mut buffer[count..];
    }
    Ok(())
}

fn read_array<const N: usize>(stream: &mut TcpStream, end: Instant) -> io::Result<[u8; N]> {
    let mut result = [0; N];
    read(stream, &mut result, end)?;
    Ok(result)
}

fn forward(ticket: &Ticket, message: &[u8]) -> io::Result<()> {
    let address = (Ipv4Addr::LOCALHOST, ticket.port).into();
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_WAIT)?;
    stream.set_write_timeout(Some(CONNECT_WAIT))?;
    let end = Instant::now() + CONVERSATION_WAIT;
    let client = random()?;
    stream.write_all(&client)?;
    let server = read_array(&mut stream, end)?;
    authenticate(
        read_array(&mut stream, end)?,
        proof(b"server", &ticket.secret, &client, &server),
    )?;
    let mut frame = Vec::with_capacity(36 + message.len());
    frame.extend_from_slice(&proof(b"client", &ticket.secret, &client, &server));
    frame.extend_from_slice(&(message.len() as u32).to_le_bytes());
    frame.extend_from_slice(message);
    stream.write_all(&frame)?;
    if read_array(&mut stream, end)? != [1] {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(())
}

fn receive(ticket: &Ticket, stream: &mut TcpStream) -> io::Result<([u8; 32], Vec<PathBuf>)> {
    stream.set_write_timeout(Some(CONNECT_WAIT))?;
    let end = Instant::now() + CONVERSATION_WAIT;
    let client = read_array(stream, end)?;
    let server = random()?;
    let mut challenge = [0; 64];
    challenge[..32].copy_from_slice(&server);
    challenge[32..].copy_from_slice(&proof(b"server", &ticket.secret, &client, &server));
    stream.write_all(&challenge)?;
    authenticate(
        read_array(stream, end)?,
        proof(b"client", &ticket.secret, &client, &server),
    )?;
    let size = u32::from_le_bytes(read_array(stream, end)?) as usize;
    if size == 0 || size > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    read(stream, &mut bytes, end)?;
    let request: Request = serde_json::from_slice(&bytes)?;
    if request.paths.is_empty() || request.paths.len() > MAX_FILES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let paths = request
        .paths
        .into_iter()
        .map(|units| {
            if units.contains(&0) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let path = decode(units);
            path.is_absolute()
                .then_some(path)
                .ok_or_else(|| io::ErrorKind::InvalidData.into())
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok((request.id, paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_two_native_paths_and_isolates_other_profiles() {
        let directory =
            PathBuf::from("artifacts").join(format!("instance-check-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let Launch::Primary(first) = choose(&directory, "first", &[]).unwrap() else {
            panic!("expected owner");
        };
        let inbox = first.listen(|| {}).unwrap();
        let paths = vec![
            PathBuf::from("Álgebra α.pdf"),
            PathBuf::from("-segundo.pdf"),
        ];
        assert!(matches!(
            choose(&directory, "first", &paths).unwrap(),
            Launch::Forwarded
        ));
        assert_eq!(
            inbox.next().unwrap(),
            paths
                .iter()
                .map(|path| std::path::absolute(path).unwrap())
                .collect::<Vec<_>>()
        );
        assert!(matches!(
            choose(&directory, "second", &[]).unwrap(),
            Launch::Primary(_)
        ));
        drop(inbox);
        assert!(matches!(
            choose(&directory, "first", &[]).unwrap(),
            Launch::Primary(_)
        ));
    }

    #[test]
    fn an_unrecognized_cookie_does_not_deliver_paths() {
        let directory =
            PathBuf::from("artifacts").join(format!("instance-auth-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let Launch::Primary(owner) = choose(&directory, "test", &[]).unwrap() else {
            panic!("expected owner");
        };
        let ticket = read_ticket(&owner.endpoint).unwrap();
        let mut wrong = ticket.clone();
        wrong.secret[0] ^= 1;
        let inbox = owner.listen(|| {}).unwrap();
        assert!(forward(&wrong, b"[]").is_err());
        assert!(inbox.next().is_none());

        let path = std::path::absolute("lectura.pdf").unwrap();
        let message = serde_json::to_vec(&Request {
            id: [1; 32],
            paths: vec![encode(&path)],
        })
        .unwrap();
        forward(&ticket, &message).unwrap();
        forward(&ticket, &message).unwrap();
        assert_eq!(inbox.next().unwrap(), vec![path]);
        assert!(inbox.next().is_none());
    }
}
