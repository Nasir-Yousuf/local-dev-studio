use std::io::{self, BufRead, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("echo-quit");

    match mode {
        "echo-quit" => {
            if let Ok(secret) = std::env::var("DB_PASSWORD") {
                println!("env-echo DB_PASSWORD={secret}");
            }
            println!("fixture-ready");
            let _ = io::stdout().flush();
            eprintln!("fixture-stderr-ok");
            let _ = io::stderr().flush();

            let stdin = io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                if line.trim() == "quit" {
                    println!("fixture-goodbye");
                    let _ = io::stdout().flush();
                    break;
                }
            }
        }
        "hang" => {
            println!("hanging-ready");
            let _ = io::stdout().flush();
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        "crash" => {
            let code: i32 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(42);
            eprintln!("crashing-with-{code}");
            let _ = io::stderr().flush();
            std::thread::sleep(Duration::from_millis(40));
            std::process::exit(code);
        }
        "tcp-listen" => {
            let port: u16 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .expect("port arg required");
            let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind tcp");
            listener.set_nonblocking(true).ok();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_c = stop.clone();

            std::thread::spawn(move || {
                let stdin = io::stdin();
                for line in stdin.lock().lines().map_while(Result::ok) {
                    if line.trim() == "quit" {
                        stop_c.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            });

            println!("tcp-ready:{port}");
            let _ = io::stdout().flush();

            while !stop.load(Ordering::SeqCst) {
                let _ = listener.accept();
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        "http-serve" => {
            let port: u16 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .expect("port arg required");
            let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind http");
            listener.set_nonblocking(true).ok();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_c = stop.clone();

            std::thread::spawn(move || {
                let stdin = io::stdin();
                for line in stdin.lock().lines().map_while(Result::ok) {
                    if line.trim() == "quit" {
                        stop_c.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            });

            println!("http-ready:{port}");
            let _ = io::stdout().flush();

            while !stop.load(Ordering::SeqCst) {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 512];
                    let _ = stream.read(&mut buf);
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
                    let _ = stream.flush();
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        "spawn-grandchild" => {
            let mut child = Command::new("ping.exe")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn grandchild");
            println!("grandchild-pid:{}", child.id());
            let _ = io::stdout().flush();
            let _ = child.wait();
        }
        other => {
            eprintln!("unknown mode: {other}");
            std::process::exit(2);
        }
    }
}
