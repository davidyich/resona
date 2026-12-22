use super::hex;
use crate::{Error, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Weak;
use std::time::Duration;
use ureq::{
    Agent,
    http::{HeaderValue, Request},
    tls::{RootCerts, TlsConfig, TlsProvider},
};
use zeroize::Zeroizing;

pub(super) trait Http: Send {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>>;
}

/// A pending response may outlive the window that started it. Never send the
/// next blob, publish a branch or apply that response after it is dismissed.
pub(super) struct Active(pub Weak<()>, pub Box<dyn Http>);
impl Http for Active {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        if self.0.strong_count() == 0 {
            return Err(Error::Changed);
        }
        let response = self.1.request(method, url, body, limit)?;
        if self.0.strong_count() == 0 {
            return Err(Error::Changed);
        }
        Ok(response)
    }
}

pub(super) struct Client {
    agent: Agent,
    token: Zeroizing<String>,
    github: bool,
}

impl Client {
    fn config(https_only: bool) -> Agent {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let builder = Agent::config_builder()
            .https_only(https_only)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .tls_config(tls);
        #[cfg(test)]
        let builder = if !https_only {
            builder
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(3)))
        } else {
            builder
        };
        builder.build().new_agent()
    }

    pub fn new(token: &str, github: bool) -> Result<Self> {
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(Error::Connection);
        }
        let agent = Self::config(true);
        Ok(Self {
            agent,
            token: Zeroizing::new(format!("Bearer {token}")),
            github,
        })
    }
}

#[test]
fn redirect_does_not_send_credentials_to_a_second_destination() -> Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let url = format!("http://{}/repo", listener.local_addr()?);
    let target = format!("{url}/other");
    let server = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut bytes = [0u8; 4096];
        let mut size = 0;
        while !bytes[..size].ends_with(b"\r\n\r\n") {
            let n = socket.read(&mut bytes[size..])?;
            if n == 0 {
                break;
            }
            size += n;
        }
        let request = String::from_utf8_lossy(&bytes[..size]).to_ascii_lowercase();
        assert!(request.contains("authorization: bearer synthetic"));
        write!(
            socket,
            "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    });
    let mut client = Client::new("synthetic", true)?;
    client.agent = Client::config(false);
    let result = client.request("GET", &url, &[], 4096);
    server.join().unwrap()?;
    assert!(matches!(result, Err(Error::Http(302))), "{result:?}");
    Ok(())
}
impl Http for Client {
    fn request(&self, method: &str, url: &str, body: &[u8], limit: u64) -> Result<Vec<u8>> {
        let mut auth = HeaderValue::from_str(&self.token).map_err(|_| Error::Connection)?;
        auth.set_sensitive(true);
        let mut request = Request::builder()
            .method(method)
            .uri(url)
            .header("Authorization", auth);
        if self.github {
            request = request
                .header("Accept", "application/vnd.github+json")
                .header("Content-Type", "application/json")
                .header("X-GitHub-Api-Version", "2022-11-28");
        } else {
            request = request.header("Content-Type", "application/octet-stream")
        }
        let request = request.body(body).map_err(|_| Error::Connection)?;
        let mut response = self.agent.run(request).map_err(|_| Error::Connection)?;
        if !response.status().is_success() {
            return Err(Error::Http(response.status().as_u16()));
        }
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|_| Error::Connection)
    }
}

pub(super) fn sha(value: &Value) -> Result<&str> {
    let id = value.as_str().ok_or(Error::InvalidArchive)?;
    if !hex(id, 40) && !hex(id, 64) {
        return Err(Error::InvalidArchive);
    }
    Ok(id)
}

pub(super) fn blob_sha256(bytes: &[u8]) -> String {
    format!(
        "{:x}",
        Sha256::new()
            .chain_update(format!("blob {}\0", bytes.len()))
            .chain_update(bytes)
            .finalize()
    )
}

pub fn verify_blob(id: &str, bytes: &[u8]) -> Result<()> {
    let actual = if hex(id, 40) {
        format!(
            "{:x}",
            sha1::Sha1::new()
                .chain_update(format!("blob {}\0", bytes.len()))
                .chain_update(bytes)
                .finalize()
        )
    } else if hex(id, 64) {
        blob_sha256(bytes)
    } else {
        return Err(Error::InvalidArchive);
    };
    if actual != id {
        return Err(Error::InvalidArchive);
    }
    Ok(())
}
