//! This test binary doubles as the capture helper. All device names, process
//! IDs, JSON replies and PCM come from the child. No host audio device opens.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use resona_audio::{
    Channel, Error, Kind, Result,
    capture::{Capture, Event, Input, query},
};
use serde_json::json;
use std::{
    env,
    io::{self, Write},
    time::{Duration, Instant},
};

fn event(capture: &mut Capture) -> Result<Event> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(value) = capture.poll(Duration::from_millis(25))? {
            return Ok(value);
        }
    }
    Err(Error::Timeout)
}

fn audio(capture: &mut Capture, expected: Channel, value: i16) -> Result<f64> {
    let Event::Audio(packet) = event(capture)? else {
        panic!("expected {expected:?} PCM");
    };
    assert_eq!(packet.channel, expected);
    assert_eq!(packet.pcm, [value]);
    Ok(packet.at)
}

fn exercise() -> Result<()> {
    let exe = env::current_exe()?;
    let apps = query::applications(&exe)?;
    assert_eq!(apps.len(), 2);
    let devices = query::microphones(&exe)?;
    assert_eq!(devices[0].name, "Студия");
    // Distinct fixture packets identify the actual capture argument selected.
    // Reopen the headset after the alternative, including a failed switch.
    assert_eq!(
        query::Microphone::playback_risk(&devices, ""),
        Some(query::Playback::Limited)
    );
    for (device, value) in [
        ("az100", 111),
        ("USB mic", 222),
        ("le-stereo", 333),
        ("az100", 111),
    ] {
        let input = Input {
            mic: true,
            mic_id: device.into(),
            ..Default::default()
        };
        let mut note = Capture::start(&exe, Kind::Note, input)?;
        assert!(matches!(event(&mut note)?, Event::Ready { has_mic: true }));
        assert_eq!(audio(&mut note, Channel::Mic, value)?, 0.);
        note.switch(Input {
            mic: true,
            mic_id: "missing".into(),
            ..Default::default()
        })?;
        assert!(matches!(event(&mut note)?,Event::SwitchFailed(msg) if msg=="Missing"));
        note.stop();
        assert!(matches!(event(&mut note)?, Event::Closed));
    }
    let probe = query::probe(&exe, query::Source::Both, &devices[0].id)?;
    assert!(!probe.mic && !probe.mic_signal && probe.system && probe.system_signal);

    let input = Input {
        pids: apps.iter().map(|app| app.pid).collect(),
        mic: true,
        mic_id: devices[0].id.clone(),
    };
    let mut capture = Capture::start(&exe, Kind::Meeting, input.clone())?;
    assert!(matches!(
        event(&mut capture)?,
        Event::Ready { has_mic: true }
    ));
    assert_eq!(audio(&mut capture, Channel::Mic, 101)?, 0.);
    assert_eq!(audio(&mut capture, Channel::System, 303)?, 0.);
    let missing = Input {
        mic_id: "missing".into(),
        mic: true,
        ..Default::default()
    };
    capture.switch(missing.clone())?;
    assert!(matches!(capture.switch(input), Err(Error::Unavailable)));
    assert!(matches!(event(&mut capture)?, Event::SwitchFailed(msg) if msg == "Missing"));
    capture.switch(Input {
        mic: true,
        mic_id: "exited-before-ready".into(),
        ..Default::default()
    })?;
    assert!(
        matches!(event(&mut capture)?, Event::SwitchFailed(msg) if msg == "Could not open the audio source.")
    );
    assert!(!capture.switching());
    capture.switch(Input::default())?;
    assert!(matches!(
        event(&mut capture)?,
        Event::Ready { has_mic: false }
    ));
    // The old process flushed after receiving stop. Its late samples must
    // precede the new process. Its post-switch packet must not survive.
    assert_eq!(audio(&mut capture, Channel::Mic, 102)?, 0.0625);
    assert!(audio(&mut capture, Channel::System, 404)? > 0.0625);
    // Closing a meeting while another source is starting must not accept
    // a late ready signal or PCM from that unconfirmed source.
    capture.switch(Input {
        mic: true,
        mic_id: "late-ready".into(),
        ..Default::default()
    })?;
    assert!(capture.switching());
    capture.stop();
    assert!(matches!(event(&mut capture)?, Event::Closed));

    let mut unavailable = Capture::start(&exe, Kind::Note, missing)?;
    assert!(matches!(event(&mut unavailable), Err(Error::Device(msg)) if msg == "Missing"));
    for kind in [Kind::Note, Kind::Dictation] {
        let mut single = Capture::start(
            &exe,
            kind,
            Input {
                mic: true,
                pids: vec![10, 20],
                ..Default::default()
            },
        )?;
        assert!(matches!(
            event(&mut single)?,
            Event::Ready { has_mic: true }
        ));
        assert!(single.switch(Input::default()).is_err());
        assert_eq!(audio(&mut single, Channel::Mic, -202)?, 0.);
        single.stop();
        assert!(matches!(event(&mut single)?, Event::Closed));
    }
    Ok(())
}

fn send(value: serde_json::Value) {
    println!("{value}");
    io::stdout().flush().unwrap();
}

fn packet(channel: Channel, at: f64, sample: i16) {
    send(
        json!({"type":"audio", "channel":channel, "at":at, "data": STANDARD.encode(sample.to_le_bytes())}),
    );
}

fn fixture(args: &[&str]) {
    match args {
        ["list"] => {
            send(json!({"type":"apps","apps":[{"name":"Call","pid":10},{"name":"Call","pid":20}]}))
        }
        ["microphones"] => send(
            json!({"type":"microphones","devices":[{"id":"USB mic","name":"Студия"},
                {"id":"az100","name":"Technics EAH-AZ100","isDefault":true,"playback":"limited"},
                {"id":"le-stereo","name":"Technics EAH-AZ100","playback":"stereo"}]}),
        ),
        ["probe", "both", "0", "USB mic"] => {
            send(json!({"type":"error","message":"Missing"}));
            send(
                json!({"type":"probe","mic":false,"micSignal":true,"system":true,"systemSignal":true}),
            );
            std::process::exit(1);
        }
        ["record", _, "0", "missing"] => send(json!({"type":"error","message":"Missing"})),
        ["record", "both", "0", "exited-before-ready"] => {}
        ["record", "both", "0", "late-ready"] => {
            let mut line = String::new();
            io::stdin().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "stop");
            send(json!({"type":"ready"}));
            packet(Channel::Mic, 0., 999);
        }
        ["record", mode, rest @ ..] => {
            send(json!({"type":"ready"}));
            match (*mode, rest) {
                ("both", ["10,20", "USB mic"]) => {
                    packet(Channel::Mic, 0., 101);
                    packet(Channel::System, 0., 303);
                }
                ("system", ["0"]) => packet(Channel::System, 0., 404),
                ("mic", ["0", "az100"]) => packet(Channel::Mic, 0., 111),
                ("mic", ["0", "USB mic"]) => packet(Channel::Mic, 0., 222),
                ("mic", ["0", "le-stereo"]) => packet(Channel::Mic, 0., 333),
                ("mic", ["0"]) => packet(Channel::Mic, 0., -202),
                _ => panic!("unexpected capture arguments"),
            }
            let mut line = String::new();
            io::stdin().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "stop");
            if *mode == "both" {
                packet(Channel::Mic, 0.0625, 102);
                packet(Channel::Mic, 60_000., 999);
            }
        }
        _ => unreachable!(),
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.first().copied() {
        Some("list" | "microphones" | "probe" | "record") => fixture(&args),
        Some("--list") => println!("capture_process: test"),
        _ if args
            .iter()
            .all(|arg| arg.starts_with('-') || "capture_process".contains(arg))
            && !args.contains(&"--ignored") =>
        {
            exercise()?
        }
        _ => {}
    }
    Ok(())
}
