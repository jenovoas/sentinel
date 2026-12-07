use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn main_starts_serves_health_and_shuts_down() {
    let reservation = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("reservar puerto");
    let port = reservation.local_addr().unwrap().port();
    drop(reservation);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sentinel-cortex"))
        .env("SENTINEL_PORT", port.to_string())
        .env(
            "SENTINEL_JWT_SECRET",
            "test-only-secret-with-at-least-32-bytes",
        )
        .env("SENTINEL_JWT_ISSUER", "sentinel-cortex-test")
        .env("SENTINEL_JWT_AUDIENCE", "sentinel-cortex-test")
        .env("SENTINEL_WS_ALLOWED_ORIGINS", "http://localhost")
        .env(
            "EBPF_MONITOR_PATH",
            "/tmp/sentinel-test-ringbuf-does-not-exist",
        )
        .env("REDIS_URL", "redis://127.0.0.1:1")
        .env("SENTINEL_CRYSTAL_RUNTIME", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("iniciar sentinel-cortex");

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut response = None;
    let mut last_error = String::new();

    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().expect("consultar proceso") {
            last_error = format!("sentinel-cortex terminó antes de responder: {status}");
            break;
        }

        match TcpStream::connect_timeout(&addr, Duration::from_millis(200)) {
            Ok(mut stream) => {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                stream
                    .write_all(
                        b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                    )
                    .unwrap();
                let mut body = String::new();
                stream.read_to_string(&mut body).unwrap();
                response = Some(body);
                break;
            }
            Err(error) => last_error = error.to_string(),
        }
        thread::sleep(Duration::from_millis(100));
    }

    let _ = child.kill();
    child.wait().expect("esperar sentinel-cortex");
    let response = response.unwrap_or_else(|| panic!("sin respuesta HTTP: {last_error}"));
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("\"status\":\"OK\""), "{response}");
}
