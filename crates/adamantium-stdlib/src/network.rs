//! Bounded TCP networking primitives.

use crate::{Error, Result};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

fn remaining(started: Instant, timeout: Duration) -> Result<Duration> {
    timeout
        .checked_sub(started.elapsed())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| Error::new("network.timeout", "exchange deadline exceeded"))
}

pub fn tcp_exchange(
    address: impl ToSocketAddrs,
    mut payload: &[u8],
    timeout: Duration,
    maximum_response_bytes: usize,
) -> Result<Vec<u8>> {
    let started = Instant::now();
    let addresses = address
        .to_socket_addrs()
        .map_err(|error| Error::new("network.resolve", error))?;
    let mut connected = None;
    let mut last_error = Error::new("network.resolve", "address resolved to no endpoints");
    for address in addresses {
        match TcpStream::connect_timeout(&address, remaining(started, timeout)?) {
            Ok(stream) => {
                connected = Some(stream);
                break;
            }
            Err(error) => last_error = Error::new("network.connect", error),
        }
    }
    let mut stream = connected.ok_or(last_error)?;
    while !payload.is_empty() {
        stream
            .set_write_timeout(Some(remaining(started, timeout)?))
            .map_err(|error| Error::new("network.timeout", error))?;
        match stream.write(payload) {
            Ok(0) => return Err(Error::new("network.write", "connection closed")),
            Ok(count) => payload = &payload[count..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::new("network.write", error)),
        }
    }
    stream
        .shutdown(Shutdown::Write)
        .map_err(|error| Error::new("network.write", error))?;
    let mut response = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        stream
            .set_read_timeout(Some(remaining(started, timeout)?))
            .map_err(|error| Error::new("network.timeout", error))?;
        let capacity = (maximum_response_bytes - response.len())
            .saturating_add(1)
            .min(buffer.len());
        match stream.read(&mut buffer[..capacity]) {
            Ok(0) => return Ok(response),
            Ok(count) => {
                if count > maximum_response_bytes - response.len() {
                    return Err(Error::new(
                        "network.read",
                        "response exceeds the size limit",
                    ));
                }
                response.extend_from_slice(&buffer[..count]);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::new("network.read", error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(reply: &'static [u8]) -> (std::net::SocketAddr, std::thread::JoinHandle<Vec<u8>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let _ = stream.read_to_end(&mut request);
            let _ = stream.write_all(reply);
            request
        });
        (address, task)
    }

    #[test]
    fn signals_request_eof_and_accepts_exact_response_limit() {
        let (address, task) = server(b"reply");
        let result = tcp_exchange(address, b"request", Duration::from_secs(1), 5);
        assert_eq!(task.join().unwrap(), b"request");
        assert_eq!(result.unwrap(), b"reply");
    }

    #[test]
    fn rejects_oversized_responses() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"too large").unwrap();
        });
        assert!(tcp_exchange(address, b"", Duration::from_secs(1), 3).is_err());
        task.join().unwrap();
    }

    #[test]
    fn retries_alternative_addresses() {
        let unavailable = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let first = unavailable.local_addr().unwrap();
        drop(unavailable);
        let (second, task) = server(b"ok");
        let result = tcp_exchange(&[first, second][..], b"", Duration::from_secs(1), 2);
        if result.is_err() {
            let _ = TcpStream::connect(second);
        }
        task.join().unwrap();
        assert_eq!(result.unwrap(), b"ok");
    }

    #[test]
    fn enforces_total_deadline_during_partial_reads() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for _ in 0..20 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let started = std::time::Instant::now();
        let result = tcp_exchange(address, b"", Duration::from_millis(100), 100);
        let elapsed = started.elapsed();
        task.join().unwrap();
        assert!(result.is_err());
        assert!(elapsed < Duration::from_millis(300), "{elapsed:?}");
    }

    #[test]
    fn invalid_address_is_reported() {
        let error =
            tcp_exchange("not a socket address", b"", Duration::from_millis(1), 1).unwrap_err();
        assert_eq!(error.operation, "network.resolve");
    }
}
