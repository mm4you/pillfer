use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, bounded};
use island_core::state::QrView;
use qrcode::{Color, QrCode};
use std::{
    fs::File,
    net::{IpAddr, Ipv4Addr, UdpSocket},
    path::PathBuf,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server};

pub fn text(value: &str) -> Result<QrView> {
    ensure!(!value.is_empty() && value.len() <= 512, "QR text size");
    let qr = QrCode::new(value.as_bytes())?;
    Ok(QrView {
        width: qr.width(),
        dark: qr
            .into_colors()
            .into_iter()
            .map(|c| c == Color::Dark)
            .collect(),
        label: String::new(),
        file: false,
    })
}

pub struct Transfer {
    pub view: QrView,
    cancel: crossbeam_channel::Sender<()>,
    finished: Receiver<()>,
    expires: Instant,
    #[cfg(test)]
    url: String,
}

impl Transfer {
    pub fn ended(&self) -> bool {
        Instant::now() >= self.expires
            || self.finished.try_recv().is_err_and(|e| e.is_disconnected())
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let _ = self.cancel.try_send(());
    }
}

pub enum Share {
    Text(QrView),
    File(Transfer),
}

impl Share {
    pub fn view(&self) -> &QrView {
        match self {
            Self::Text(view) => view,
            Self::File(transfer) => &transfer.view,
        }
    }
}

pub fn prepare(file: bool, data: String) -> Receiver<Result<Share>> {
    let (tx, rx) = bounded(1);
    let _ = std::thread::Builder::new()
        .name("pillfer-qr".into())
        .spawn(move || {
            let result = if file {
                start(data.into()).map(Share::File)
            } else {
                text(&data).map(Share::Text)
            };
            let _ = tx.send(result);
        });
    rx
}

fn start(path: PathBuf) -> Result<Transfer> {
    let addr = private_route()?;
    serve(addr, path, move || {
        private_route().is_ok_and(|current| current == addr)
    })
}

fn private_route() -> Result<Ipv4Addr> {
    // UDP connect asks Windows for its default route without sending a packet.
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    route.connect("192.0.2.1:80")?;
    let IpAddr::V4(addr) = route.local_addr()?.ip() else {
        anyhow::bail!("IPv4 required")
    };
    ensure!(addr.is_private(), "No private network");
    Ok(addr)
}

fn serve(
    addr: Ipv4Addr,
    path: PathBuf,
    connected: impl Fn() -> bool + Send + 'static,
) -> Result<Transfer> {
    let file = File::open(&path)?;
    ensure!(file.metadata()?.is_file(), "Select a file");
    let name = path
        .file_name()
        .context("Filename")?
        .to_string_lossy()
        .into_owned();
    let mut token = [0u8; 16];
    getrandom::fill(&mut token).map_err(|_| anyhow::anyhow!("Session ID unavailable"))?;
    let resource = format!("/{}", hex::encode(token));
    let server = Server::http((addr, 0)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let url = format!("http://{}{resource}", server.server_addr());
    let mut view = text(&url)?;
    view.label = name.clone();
    view.file = true;
    let expires = Instant::now() + Duration::from_secs(300);
    let (cancel, stop) = bounded(1);
    let (running, finished) = bounded(1);
    std::thread::Builder::new()
        .name("pillfer-share".into())
        .spawn(move || {
            let _running = running;
            let mut next_check = Instant::now();
            let mut valid = true;
            download(server, file, name, resource, move || {
                let now = Instant::now();
                if !valid || now >= expires || !stop.is_empty() {
                    return false;
                }
                if now >= next_check {
                    valid = connected();
                    if !valid {
                        return false;
                    }
                    next_check = now + Duration::from_secs(1);
                }
                true
            });
        })?;
    Ok(Transfer {
        view,
        cancel,
        finished,
        expires,
        #[cfg(test)]
        url,
    })
}

struct CheckedReader<'a, R> {
    source: R,
    active: &'a mut dyn FnMut() -> bool,
}

impl<R: std::io::Read> std::io::Read for CheckedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !(self.active)() {
            return Err(std::io::ErrorKind::ConnectionAborted.into());
        }
        self.source.read(buf)
    }
}

fn download(
    server: Server,
    mut file: File,
    name: String,
    resource: String,
    mut active: impl FnMut() -> bool,
) {
    use std::io::Seek;
    let encoded: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
    let disposition = format!("attachment; filename*=UTF-8''{encoded}");
    while active() {
        let request = match server.recv_timeout(Duration::from_millis(150)) {
            Ok(Some(request)) => request,
            Ok(None) => continue,
            Err(_) => break,
        };
        if !active() {
            break;
        }
        if request.method() != &Method::Get || request.url() != resource {
            let _ = request.respond(Response::empty(404));
            continue;
        }
        if file.rewind().is_err() {
            break;
        }
        let Ok(metadata) = file.metadata() else { break };
        let reader = CheckedReader {
            source: &mut file,
            active: &mut active,
        };
        let response = Response::new(
            tiny_http::StatusCode(200),
            vec![],
            reader,
            metadata.len().try_into().ok(),
            None,
        )
        .with_header(Header::from_bytes("Content-Disposition", &disposition[..]).unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
        .with_header(Header::from_bytes("Content-Type", "application/octet-stream").unwrap());
        let _ = request.respond(response);
    }
}

#[test]
fn local_share_matches_qr_and_rejects_other_routes() -> Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Ảnh thử.txt");
    std::fs::write(&path, b"sample file")?;
    let (disconnect, network) = bounded(1);
    let transfer = serve(Ipv4Addr::LOCALHOST, path, move || network.is_empty())?;
    assert!(!transfer.ended());
    assert_eq!(transfer.view.dark, text(&transfer.url)?.dark);
    let (address, route) = transfer
        .url
        .trim_start_matches("http://")
        .split_once('/')
        .unwrap();
    let request = |route: &str| -> Result<String> {
        let mut stream = TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(
            stream,
            "GET /{route} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply)?;
        Ok(reply)
    };
    assert!(request("wrong")?.contains("404"));
    for _ in 0..2 {
        let reply = request(route)?;
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(reply.ends_with("sample file"));
    }
    disconnect.send(())?;
    assert!(
        transfer
            .finished
            .recv_timeout(Duration::from_secs(4))
            .unwrap_err()
            .is_disconnected()
    );
    assert!(transfer.ended());
    assert!(text("Đảo").is_ok());
    assert!(text(&"a".repeat(513)).is_err());
    Ok(())
}

#[test]
fn closing_the_share_stops_the_listener() -> Result<()> {
    use std::net::{SocketAddr, TcpStream};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shared.txt");
    std::fs::write(&path, b"sample file")?;
    let transfer = serve(Ipv4Addr::LOCALHOST, path, || true)?;
    let address: SocketAddr = transfer.url.trim_start_matches("http://").split_once('/').unwrap().0.parse()?;
    let connect = || TcpStream::connect_timeout(&address, Duration::from_millis(100));
    assert!(connect().is_ok());
    let finished = transfer.finished.clone();
    drop(transfer);
    assert!(finished.recv_timeout(Duration::from_secs(4)).unwrap_err().is_disconnected());
    // tiny_http wakes its accept thread on drop and closes the socket there.
    let deadline = Instant::now() + Duration::from_secs(2);
    while connect().is_ok() {
        assert!(Instant::now() < deadline, "share listener is still open");
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn stopped_transfer_cannot_read_the_next_chunk() {
    use std::io::{ErrorKind, Read};
    let mut allowed = [true, false].into_iter();
    let mut active = || allowed.next().unwrap();
    let mut reader = CheckedReader {
        source: &b"abcdef"[..],
        active: &mut active,
    };
    let mut buf = [0; 3];
    reader.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"abc");
    assert_eq!(
        reader.read(&mut buf).unwrap_err().kind(),
        ErrorKind::ConnectionAborted
    );
    assert_eq!(reader.source, b"def");
}
