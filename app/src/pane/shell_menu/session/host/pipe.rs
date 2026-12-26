//! Private, length-delimited frames over the two inherited stdio pipes.
//! The blocking reads never own Shell objects. Each STA can pump sent
//! messages while the other end is building, tracking, or invoking a menu.
use super::super::{event, wait};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    os::windows::io::{AsRawHandle, OwnedHandle, RawHandle},
    sync::{Arc, mpsc},
    time::Duration,
};
use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::SetEvent};

const MAX_FRAME: usize = 16 * 1024 * 1024;

fn io_error(error: impl std::fmt::Display) -> String {
    format!("Shell menu pipe: {error}")
}

pub(super) fn send(out: &mut impl Write, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(io_error)?;
    if bytes.len() > MAX_FRAME {
        return Err("Shell menu request or response is too large".into());
    }
    out.write_all(&(bytes.len() as u32).to_le_bytes())
        .and_then(|()| out.write_all(&bytes))
        .and_then(|()| out.flush())
        .map_err(io_error)
}

fn read<T: DeserializeOwned>(input: &mut impl Read) -> Result<T, String> {
    let mut size = [0; 4];
    input.read_exact(&mut size).map_err(io_error)?;
    let size = u32::from_le_bytes(size) as usize;
    if !(1..=MAX_FRAME).contains(&size) {
        return Err("Invalid Shell menu frame size".into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).map_err(io_error)?;
    serde_json::from_slice(&bytes).map_err(io_error)
}

pub(super) struct Inbox<T> {
    ready: Arc<OwnedHandle>,
    incoming: mpsc::Receiver<Result<T, String>>,
}

impl<T: DeserializeOwned + Send + 'static> Inbox<T> {
    pub(super) fn new(mut input: impl Read + Send + 'static) -> Result<Self, String> {
        // One slot per auto-reset signal, including a final EOF/error.
        let (tx, incoming) = mpsc::sync_channel(1);
        let ready = Arc::new(event()?);
        let wake = Arc::clone(&ready);
        std::thread::Builder::new()
            .name("menu-pipe".into())
            .spawn(move || {
                loop {
                    let frame = read(&mut input);
                    let failed = frame.is_err();
                    if tx.send(frame).is_err() {
                        break;
                    }
                    unsafe { SetEvent(wake.as_raw_handle()) };
                    if failed {
                        break;
                    }
                }
            })
            .map_err(io_error)?;
        Ok(Self { ready, incoming })
    }

    pub(super) fn receive(&self, peer: RawHandle, timeout: Option<Duration>) -> Result<T, String> {
        self.receive_until(peer, timeout, None)
    }

    pub(super) fn receive_until(
        &self,
        peer: RawHandle,
        timeout: Option<Duration>,
        cancel: Option<RawHandle>,
    ) -> Result<T, String> {
        self.receive_or_wake(peer, timeout, cancel)?
            .ok_or_else(|| "Shell menu preparation cancelled".into())
    }

    // A wake can mean the pane has a real selection for a speculative host.
    // Keep the reply pending in that case. An error or EOF is still terminal.
    pub(super) fn receive_or_wake(
        &self,
        peer: RawHandle,
        timeout: Option<Duration>,
        cancel: Option<RawHandle>,
    ) -> Result<Option<T>, String> {
        let handles = [self.ready.as_raw_handle(), peer, cancel.unwrap_or_default()];
        let count = if cancel.is_some() { 3 } else { 2 };
        match wait(&handles[..count], timeout)? {
            0 => self.incoming.recv().map_err(io_error)?.map(Some),
            2 => Ok(None),
            WAIT_TIMEOUT => Err("Shell menu host timed out while preparing the menu".into()),
            _ => Err("Shell menu process exited unexpectedly".into()),
        }
    }
}
