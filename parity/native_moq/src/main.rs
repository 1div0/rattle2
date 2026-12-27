//! `parity-native-moq IMAGE` has moq's own client publish and subscribe over QUIC on loopback, with the native image of
//! `rattle/native_ffi` as its server. That sends the client's broadcast `in` back as `out`.
//!
//! Nothing here knows our code. What the server says of each connection comes from its standard output.

use std::process::Stdio;
use std::time::Duration;

use moq_net::frame::Frame;
use moq_net::{Timescale, Timestamp, Version, datagram, origin, track};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};

const PATIENCE: Duration = Duration::from_secs(20);
/// Each has a frame that is longer than any packet, and the last one more than a stream's first window.
const GROUPS: u64 = 30;
const LARGE: usize = 2_000_000;
/// How many datagrams have to come back. Any may be lost, so more go out until then.
const BEATS: usize = 50;
/// How many clients there are at once.
const CLIENTS: usize = 6;

struct Server {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
    port: u16,
}

impl Server {
    async fn start(image: &str, protocols: &str, clients: usize) -> Self {
        let mut child = Command::new(image)
            .args(["serve", protocols, &clients.to_string()])
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("the image starts");
        let mut lines = BufReader::new(child.stdout.take().expect("it is piped")).lines();
        let line = lines
            .next_line()
            .await
            .expect("it can be read")
            .expect("it says its port");
        let port = line
            .strip_prefix("port ")
            .and_then(|it| it.parse().ok())
            .expect("it says its port");
        Self { child, lines, port }
    }

    /// Why a connection was over.
    async fn why(&mut self) -> String {
        self.lines
            .next_line()
            .await
            .expect("it can be read")
            .expect("it says why")
    }

    async fn end(mut self) {
        assert!(
            self.child.wait().await.expect("it ends").success(),
            "the server failed"
        );
    }
}

fn versions(names: &[&str]) -> Vec<Version> {
    names
        .iter()
        .map(|it| it.parse().expect("moq knows it"))
        .collect()
}

fn client(versions: Vec<Version>) -> moq_tokio::Client {
    let mut config = moq_tokio::connect::Config::default();
    // The server makes a new certificate each time.
    config.tls.insecure = Some(true);
    config.version = versions;
    config.init(Default::default()).expect("the client starts")
}

fn url(port: u16) -> url::Url {
    format!("moqt://127.0.0.1:{port}").parse().expect("a URL")
}

fn payload(group: u64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|at| (group as usize * 31 + at * 7 + at / 251) as u8)
        .collect()
}

/// The frames of a group, one of them empty.
fn frames(group: u64) -> [Vec<u8>; 3] {
    let len = if group + 1 == GROUPS {
        LARGE
    } else {
        3000 + group as usize
    };
    [payload(group, len), Vec::new(), payload(group + 1, 9)]
}

fn beat_of(at: u64) -> Vec<u8> {
    payload(at, 1 + at as usize * 37 % 1000)
}

/// Everything that a client can say and hear, over one connection.
async fn echo(port: u16, versions: Vec<Version>) {
    let (ours, theirs) = (moq_tokio::origin::spawn(), moq_tokio::origin::spawn());
    let route = ours
        .route("in", origin::RouteOptions::hidden())
        .expect("a route");
    let broadcast = route.broadcast();
    let video = broadcast
        .create_track("video", track::Info::default())
        .expect("a track");
    let timed = datagram::Info::default().with_timescale(Timescale::MILLI);
    let mut beat = broadcast.create_datagrams("beat", timed).expect("a track");
    route.announce().expect("it is announced");

    let url = url(port);
    let consumer = theirs.consume();
    let mut announced = consumer.announced();
    let connection = client(versions)
        .with_publisher(&ours)
        .with_subscriber(theirs)
        .with_reconnect(false)
        .connect(url)
        .await
        .expect("it connects");
    let path = loop {
        match announced.next().await.expect("the server announces") {
            moq_net::announce::Event::Present(update) => break update.prefix,
            _ => continue,
        }
    };
    assert_eq!(path.as_str(), "out");
    let version = connection.version().expect("it is connected");
    assert_eq!(version.as_str(), "moq-lite-07");

    let back = consumer
        .request("out", None)
        .await
        .expect("the broadcast is there");
    let mut heard = back.datagrams("beat").expect("a track");
    let mut seen = back
        .track("video")
        .expect("a track")
        .subscribe(None)
        .await
        .expect("it is subscribed");
    for key in 0..GROUPS {
        let mut group = None;
        for (at, bytes) in frames(key).into_iter().enumerate() {
            let frame = Frame::new(Timestamp::unscaled(key), bytes);
            match &mut group {
                None => group = Some(video.append_group(frame).expect("a group")),
                Some(group) => group
                    .write_frame(frame)
                    .unwrap_or_else(|it| panic!("frame {at}: {it}")),
            }
        }
        group.expect("it has frames").finish().expect("it ends");
        // One at a time, as any subscriber may skip an older group for a newer one.
        let mut group = seen.recv_group().await.expect("no error").expect("a group");
        for bytes in frames(key) {
            let frame = group
                .read_frame()
                .await
                .expect("no error")
                .expect("a frame");
            assert!(
                frame.payload[..] == bytes[..],
                "group {key} came back otherwise"
            );
        }
        assert!(group.read_frame().await.expect("no error").is_none());
    }

    // The first are lost if a side isn't subscribed yet, and any may be.
    heard.info().await.expect("the server says what they are");
    let (mut count, mut at) = (0, 0u64);
    while count < BEATS {
        let payload = beat_of(at);
        beat.write(datagram::Datagram::new(
            Timestamp::from_millis(at).expect("in range"),
            payload,
        ))
        .expect("it is sent");
        at += 1;
        while let Ok(it) = tokio::time::timeout(Duration::from_millis(5), heard.recv()).await {
            let it = it.expect("no error").expect("it goes on");
            let at = it.timestamp.as_millis().expect("in range") as u64;
            assert!(
                it.payload[..] == beat_of(at)[..],
                "datagram {at} came back otherwise"
            );
            count += 1;
        }
    }

    let _track = video.finish().expect("it ends");
    beat.finish();
    assert!(
        seen.recv_group().await.expect("no error").is_none(),
        "the track ends too"
    );
    assert!(heard.recv().await.expect("no error").is_none());
    connection.close().await.expect("it closes");
}

/// Connects without success, and gives what the client says of it.
async fn refused(port: u16, version: &str) -> String {
    let url = url(port);
    let origin = moq_tokio::origin::spawn();
    let client = client(versions(&[version]))
        .with_publisher(&origin)
        .with_reconnect(false);
    match client.connect(url).await {
        Err(it) => it.to_string(),
        Ok(connection) => connection
            .closed()
            .await
            .expect_err("it can't go on")
            .to_string(),
    }
}

async fn all(image: &str) {
    const BOTH: &str = "moq-lite-07,moql";
    // ALPN picks the version, also from all that the client has.
    for names in [&["moq-lite-07"][..], &[]] {
        let mut server = Server::start(image, BOTH, 1).await;
        echo(server.port, versions(names)).await;
        println!("{names:?}: {}", server.why().await);
        server.end().await;
    }
    // ALPN only says that it is MoQ Lite, and a SETUP picks the version.
    let mut server = Server::start(image, "moql", 1).await;
    echo(
        server.port,
        versions(&["moq-lite-02", "moq-lite-07", "moq-lite-01"]),
    )
    .await;
    println!("SETUP: {}", server.why().await);
    server.end().await;

    let server = Server::start(image, BOTH, CLIENTS).await;
    let clients: Vec<_> = (0..CLIENTS)
        .map(|_| tokio::spawn(echo(server.port, versions(&["moq-lite-07"]))))
        .collect();
    for it in clients {
        it.await.expect("each gets its own back");
    }
    server.end().await;

    // TLS has no protocol for these. 0x178 is its alert, `no_application_protocol`.
    for version in ["moq-lite-06", "moq-transport-18"] {
        let mut server = Server::start(image, BOTH, 1).await;
        let ours = refused(server.port, version).await;
        let theirs = server.why().await;
        println!("{version}: {ours} | {theirs}");
        assert!(theirs.starts_with("fault 376 ") || theirs == "refused");
        server.end().await;
    }
    // These two still are `moql`, so that the SETUP refuses them.
    for version in ["moq-lite-01", "moq-lite-02"] {
        let mut server = Server::start(image, BOTH, 1).await;
        let ours = refused(server.port, version).await;
        let theirs = server.why().await;
        println!("{version}: {ours} | {theirs}");
        assert!(theirs.starts_with("closed 21 unsupported MoQ version"));
        server.end().await;
    }
}

#[tokio::main]
async fn main() {
    let image = std::env::args()
        .nth(1)
        .expect("usage: parity-native-moq IMAGE");
    tokio::time::timeout(PATIENCE * 5, all(&image))
        .await
        .expect("it takes no longer");
    println!("all as they should");
}
