use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::windows::io::AsRawHandle,
    path::Path,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    System::{SystemInformation::GetLocalTime, Time::SystemTimeToFileTime},
};

#[cfg(test)]
mod tests;

const MAX_READ: u64 = 16 * 1024;
const MINUTE: u64 = 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Unknown,
    Connecting,
    Connected,
    Retrying,
    Disconnected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    FiveMinutesLeft,
    Limit,
    Lost,
}

// Compare local wall times because the desktop app logs local dates without offsets.
fn millis(t: &SYSTEMTIME) -> Option<u64> {
    let mut filetime = FILETIME::default();
    if unsafe { SystemTimeToFileTime(t, &mut filetime) } == 0 {
        return None;
    }
    Some((((filetime.dwHighDateTime as u64) << 32) | filetime.dwLowDateTime as u64) / 10_000)
}

pub(super) fn now() -> u64 {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    millis(&t).unwrap_or_default()
}

fn timestamp(line: &str) -> Option<u64> {
    let t = line.get(..23)?;
    millis(&SYSTEMTIME {
        wYear: t.get(..4)?.parse().ok()?,
        wMonth: t.get(5..7)?.parse().ok()?,
        wDay: t.get(8..10)?.parse().ok()?,
        wHour: t.get(11..13)?.parse().ok()?,
        wMinute: t.get(14..16)?.parse().ok()?,
        wSecond: t.get(17..19)?.parse().ok()?,
        wMilliseconds: t.get(20..23)?.parse().ok()?,
        ..Default::default()
    })
}

#[derive(Default)]
pub(super) struct Session {
    status: Status,
    started: Option<u64>,
    android: bool,
    audio: bool,
    confirmed: bool,
    warned: bool,
    tcp_lost_at: Option<u64>,
    stopped: Option<(u64, Notice)>,
}

impl Session {
    fn line(&mut self, line: &str) {
        let Some((_, message)) = line.split_once("] ") else {
            return;
        };
        let Some(at) = timestamp(line) else { return };
        if message.starts_with("Version: ") {
            *self = Self::default();
        } else if message.starts_with("Remotely connecting to ") {
            *self = Self {
                status: Status::Connecting,
                started: Some(at),
                ..Default::default()
            };
        } else if message.starts_with("Received server config") {
            self.android = message.contains("os: ANDROID");
            self.audio = false;
            self.status = Status::Connecting;
        } else if message.starts_with("New audio config") && self.android {
            self.audio = true;
        } else if message.starts_with("Retry succeeded, playback resumed") && self.android {
            self.audio = true;
            self.started = Some(at);
            self.warned = false;
            self.status = Status::Connecting;
        } else if message.starts_with("Stopping the player") {
            let manual = message.contains("user_requested");
            let limit = message.contains("reason: unknown")
                && self.started.is_some_and(|start| {
                    (at.saturating_sub(start)).abs_diff(60 * MINUTE) <= 30_000
                });
            let notice = if limit { Notice::Limit } else { Notice::Lost };
            *self = Self {
                status: Status::Disconnected,
                stopped: (self.confirmed && !manual).then_some((at, notice)),
                ..Default::default()
            };
        } else if self.confirmed
            && (message.starts_with("Stopped listening to audio packets")
                || message.starts_with("UDP socket timed out")
                || message.starts_with("Retrying"))
        {
            self.status = Status::Retrying;
            self.audio = false;
        }
    }

    fn reconcile(&mut self, time: u64, tcp: bool, early: bool) -> (Status, Option<Notice>) {
        if self.status == Status::Disconnected {
            if tcp {
                return (Status::Unknown, None);
            }
            // Only a new stop of a session observed live can alert, never a historical stop.
            let notice = self
                .stopped
                .take()
                .filter(|(at, _)| time.abs_diff(*at) <= MINUTE)
                .map(|(_, n)| n);
            return (Status::Disconnected, notice);
        }
        // A dropped socket may still recover via AudioRelay's built-in retry.
        // A user_requested stop during this grace period cancels the warning.
        if tcp {
            self.tcp_lost_at = None;
        } else if self.confirmed {
            let since = *self.tcp_lost_at.get_or_insert(time);
            if time.saturating_sub(since) >= 5 * MINUTE {
                *self = Self {
                    status: Status::Disconnected,
                    ..Default::default()
                };
                return (Status::Disconnected, Some(Notice::Lost));
            }
        }
        if self.android && self.audio && tcp {
            self.confirmed = true;
            self.status = Status::Connected;
            if early
                && !self.warned
                && self.started.is_some_and(|start| {
                    (55 * MINUTE..60 * MINUTE).contains(&time.saturating_sub(start))
                })
            {
                self.warned = true;
                return (self.status, Some(Notice::FiveMinutesLeft));
            }
        } else if self.confirmed && !tcp {
            self.status = Status::Retrying;
        } else if self.status == Status::Connecting
            && !tcp
            && self
                .started
                .is_some_and(|start| time.saturating_sub(start) > MINUTE)
        {
            return (Status::Unknown, None);
        }
        (self.status, None)
    }
}

#[derive(Default)]
pub(super) struct Reader {
    identity: Option<(u32, u32, u32)>,
    offset: u64,
    partial: Vec<u8>,
    session: Session,
}

impl Reader {
    fn read_events(&mut self, path: &Path) -> io::Result<()> {
        let mut file = File::open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let id = (
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        );
        let len = ((info.nFileSizeHigh as u64) << 32) | info.nFileSizeLow as u64;
        let initial = self.identity.is_none();
        let rotated = self.identity != Some(id) || len < self.offset;
        let mut start = if rotated { 0 } else { self.offset };
        // On attachment, skip the head even on a short existing file. On rotation
        // offset zero is the beginning of the new stream. Never replay a backlog.
        if initial {
            start = len / 8;
        }
        let clipped = len.saturating_sub(MAX_READ) > start;
        if clipped {
            start = len - MAX_READ;
        }
        let mut bytes = vec![0; (len - start) as usize];
        if !bytes.is_empty() {
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut bytes)?;
        }
        if rotated || clipped {
            self.partial.clear();
            if clipped || initial {
                self.session = Session::default();
            }
        }
        self.identity = Some(id);
        self.offset = len;
        let mut skip = (rotated || clipped) && start != 0;
        for chunk in bytes.split_inclusive(|b| *b == b'\n') {
            if skip {
                skip = false;
                continue;
            }
            self.partial.extend_from_slice(chunk);
            if chunk.ends_with(b"\n") {
                self.session.line(&String::from_utf8_lossy(&self.partial));
                self.partial.clear();
            } else if self.partial.len() > MAX_READ as usize {
                self.partial.clear();
            }
        }
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        path: &Path,
        tcp: impl FnOnce() -> io::Result<bool>,
        time: u64,
        early: bool,
    ) -> (Status, Option<Notice>) {
        if self.read_events(path).is_err() {
            return (Status::Unknown, None);
        }
        if self.session.status == Status::Unknown {
            return (Status::Unknown, None);
        }
        match tcp() {
            Ok(connected) => self.session.reconcile(time, connected, early),
            Err(_) => (Status::Unknown, None),
        }
    }
}
