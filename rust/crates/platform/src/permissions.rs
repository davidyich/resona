//! Explicit microphone permission request from Resona.app. The capture helper
//! checks the effective grant separately and does not start a recording here.
use block2::RcBlock;
use objc2::{
    msg_send,
    runtime::{AnyClass, AnyObject, Bool},
};
use std::{io, sync::mpsc, time::Duration};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: *const AnyObject;
}

/// Call from a background worker only, after the user's Allow action. Do not
/// prompt again after a denial. The UI can link to System Settings instead.
pub fn request_microphone() -> io::Result<bool> {
    let class = AnyClass::get(c"AVCaptureDevice").ok_or(io::ErrorKind::Unsupported)?;
    // SAFETY: AVMediaTypeAudio is a process-lifetime NSString exported by
    // AVFoundation and authorizationStatusForMediaType returns NSInteger.
    let audio = unsafe { AVMediaTypeAudio.as_ref() }.ok_or(io::ErrorKind::Unsupported)?;
    let status: isize = unsafe { msg_send![class, authorizationStatusForMediaType: audio] };
    match status {
        3 => return Ok(true),
        1 | 2 => return Ok(false),
        0 => {}
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let (send, recv) = mpsc::channel();
    let completion: RcBlock<dyn Fn(Bool)> = RcBlock::new(move |granted: Bool| {
        let _ = send.send(granted.as_bool());
    });
    // SAFETY: +requestAccessForMediaType:completionHandler: accepts a copied
    // void (^)(BOOL) block. It owns the sole sender, with no borrowed state.
    let (): () =
        unsafe { msg_send![class,requestAccessForMediaType:audio,completionHandler:&*completion] };
    drop(completion);
    recv.recv_timeout(Duration::from_secs(120))
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::BrokenPipe.into(),
            mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut.into(),
        })
}
