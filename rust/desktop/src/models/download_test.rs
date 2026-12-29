use crate::{Language, compact::render_test::hidden_steps};
use anyhow::{Context as _, Result, ensure};
use gpui::{div, prelude::*};
use resona_audio::{Kind, speech::ModelId};
use serde_json::json;
use std::{
    fs,
    io::{self, Read},
    sync::mpsc,
    time::Duration,
};

#[test]
#[ignore = "downloads the pinned TinyASR files from Hugging Face into a disposable store"]
fn tinyasr_download_verifies_one_complete_model() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let store = super::ModelStore::new(tmp.path());
    let job = super::Download::default();
    let id = ModelId::Tinyasr;
    super::fetch_model(store.clone(), id, &job)?;
    ensure!(job.percent() == 100);
    ensure!(store.verified(id, &job.cancel)?.is_some());
    ensure!(fs::read_dir(tmp.path())?.count() == 1);
    Ok(())
}

// Pause after four writes, when a nonzero transfer rate has been published.
// This reader provides no network, disk capacity changes or usable weights.
struct Body {
    left: usize,
    resume: mpsc::Receiver<()>,
}
impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            self.resume
                .recv_timeout(Duration::from_secs(5))
                .map_err(io::Error::other)?;
            return Err(io::ErrorKind::StorageFull.into());
        }
        self.left -= 1;
        if self.left == 0 {
            std::thread::sleep(Duration::from_millis(330));
        }
        buf.fill(0);
        Ok(buf.len())
    }
}

#[test]
#[ignore = "hidden GPUI, synthetic interrupted transfer, no network"]
fn hidden_failed_download_keeps_selection() -> Result<()> {
    const FAILURE: &str = "Could not download the model. Check your connection and try again.";
    let model = ModelId::WhisperSmall;
    let mut resume = None::<mpsc::Sender<()>>;
    let mut stage = 0;
    hidden_steps(
        |app, cx| div().child(app.voice(cx)),
        move |owner, win, cx| {
            let ready = owner.update(cx, |app, cx| -> Result<bool> {
                if stage == 0 {
                    app.profile.library.update_settings(json!({
                        "meeting": "gigaam4", "meetingChosen": true
                    }))?;
                    app.lang = Language::Ru;
                }
                ensure!(app.profile.library.settings()["meeting"] == "gigaam4");
                if let Some(active) = app.models.transfer(model) {
                    let job = &active.job;
                    let Some(done) = resume.as_ref() else {
                        return Ok(false);
                    };
                    if job.speed.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                        return Ok(false);
                    }
                    ensure!(app.models.progress().is_some_and(|(_, p)| p > 0 && p < 100));
                    if stage == 2 {
                        // A second click requests cancellation without starting another transfer.
                        app.download(model, cx);
                    }
                    done.send(())?;
                    resume = None;
                    return Ok(false);
                }
                if stage > 0 {
                    let dir = app.profile.models();
                    ensure!(
                        fs::read_dir(dir)?.next().is_none(),
                        "partial download survived"
                    );
                    ensure!(app.profile.model_store().resolve(model)?.is_none());
                    let message = app.error.take();
                    match stage {
                        1 => ensure!(
                            message.as_deref() == Some("Недостаточно места для модели."),
                            "{message:?}"
                        ),
                        2 => ensure!(message.is_none(), "cancel should have no warning"),
                        3 => {
                            ensure!(message.context("missing warning")? == FAILURE);
                            return Ok(true);
                        }
                        _ => unreachable!(),
                    }
                }
                if stage == 2 {
                    app.lang = Language::En;
                    app.begin_download(
                        model,
                        Some(Kind::Meeting),
                        |store, id, job| job.save(store, id, b"short".as_slice()),
                        cx,
                    );
                } else {
                    let (tx, rx) = mpsc::channel();
                    resume = Some(tx);
                    app.begin_download(
                        model,
                        Some(Kind::Meeting),
                        move |store, id, job| {
                            job.save(
                                store,
                                id,
                                Body {
                                    left: 4,
                                    resume: rx,
                                },
                            )
                        },
                        cx,
                    );
                }
                stage += 1;
                Ok(false)
            })?;
            win.refresh();
            win.draw(cx).clear(cx);
            Ok(ready)
        },
    )
}

// Production accepts HTTPS only. These tests use just the loopback address
// and bypass system proxy settings, including when a proxy is installed.
fn local_server(job: &super::Download) -> Result<(std::net::TcpListener, String)> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let url = format!("http://{}/fixture", listener.local_addr()?);
    job.client
        .set(
            ureq::Agent::config_builder()
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(8)))
                .build()
                .new_agent(),
        )
        .unwrap();
    Ok((listener, url))
}

fn accept_request(listener: std::net::TcpListener) -> Result<std::net::TcpStream> {
    use std::{thread, time::Instant};
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut peer = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                ensure!(Instant::now() < deadline, "local fixture did not connect");
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.into()),
        }
    };
    peer.set_nonblocking(false)?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    peer.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut request = [0; 1024];
    let mut n = 0;
    while !request[..n].ends_with(b"\r\n\r\n") {
        let bytes = peer.read(&mut request[n..])?;
        ensure!(bytes != 0, "missing local fixture request");
        n += bytes;
    }
    Ok(peer)
}

#[test]
fn cancel_interrupts_stalled_headers_and_partial_file() -> Result<()> {
    use super::{Download, ModelStore};
    use std::{io::Write, sync::Arc, thread, time::Instant};

    for send_headers in [false, true] {
        let temp = tempfile::tempdir()?;
        let store = ModelStore::new(temp.path());
        let job = Arc::new(Download::default());
        let (listener, url) = local_server(&job)?;
        let (done, outcome) = mpsc::channel();
        let worker = job.clone();
        let task = thread::spawn(move || {
            let result = worker
                .fetch(&url)
                .map_err(anyhow::Error::from)
                .and_then(|body| worker.save(store, ModelId::WhisperSmall, body));
            let _ = done.send(result);
        });
        let mut peer = accept_request(listener)?;
        if send_headers {
            peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 330000000\r\n\r\n")?;
            peer.write_all(&[0x5a; 96 * 1024])?;
            let deadline = Instant::now() + Duration::from_secs(3);
            // DirEntry caches the original (zero) length on Windows.
            while !fs::read_dir(temp.path())?
                .any(|entry| entry.is_ok_and(|f| fs::metadata(f.path()).is_ok_and(|m| m.len() > 0)))
            {
                ensure!(
                    Instant::now() < deadline,
                    "partial file did not receive data"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }
        ensure!(matches!(outcome.try_recv(), Err(mpsc::TryRecvError::Empty)));
        job.stop();
        ensure!(outcome.recv_timeout(Duration::from_secs(2))?.is_err());
        task.join().unwrap();
        ensure!(fs::read_dir(temp.path())?.next().is_none());
        drop(peer);
    }
    Ok(())
}

#[test]
fn streamed_body_preserves_order_for_small_consumer_reads() -> Result<()> {
    use std::{io::Write, thread};
    let job = super::Download::default();
    let (listener, url) = local_server(&job)?;
    let data: Vec<u8> = (0..450_997).map(|i| (i % 251) as u8).collect();
    let producer = thread::spawn(move || -> Result<_> {
        let mut peer = accept_request(listener)?;
        write!(
            peer,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            data.len()
        )?;
        for chunk in data.chunks(13_109) {
            peer.write_all(chunk)?;
        }
        Ok(data)
    });
    let mut reader = job.fetch(&url)?;
    let mut buffer = [0; 997];
    let mut received = Vec::new();
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        received.extend_from_slice(&buffer[..n]);
    }
    let source = producer.join().unwrap()?;
    ensure!(source == received && reader.read(&mut buffer)? == 0);
    Ok(())
}
