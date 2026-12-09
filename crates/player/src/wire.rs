//! Messages between the app and the player host process, over the host's stdin and stdout.
//!
//! The app opens with [`Request::Start`], saying what its renderer can draw; the host answers
//! with [`Message::Started`] once libmpv and a matching video output are up. Each message is a
//! length-prefixed JSON header, then a length-prefixed payload (empty except for software
//! frames, whose pixels it carries). Lengths are little-endian `u32`s.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::libmpv::VideoImport;
use crate::{Error, PlayerEvent};

/// Largest header or payload accepted (an 8K frame is about 130 MB).
const MAX_LEN: usize = 256 << 20;

/// App to host.
#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    /// The first message, once: start libmpv with a video output whose frames the app can
    /// import. Answered with [`Message::Started`].
    Start { import: VideoImport },
    /// An mpv command; answered with [`Message::Reply`].
    Command { id: u64, args: Vec<Value> },
    /// An mpv property; answered with [`Message::Reply`].
    SetProperty { id: u64, name: String, value: Value },
    /// Reads an mpv property as text (JSON for a list or map); answered with [`Message::Reply`]
    /// carrying the text.
    GetProperty { id: u64, name: String },
    /// The video's on-screen size in device pixels.
    SetTarget { width: u32, height: u32 },
    /// mpv properties as text; answered with [`Message::Properties`].
    GetProperties { id: u64, names: Vec<String> },
}

/// Host to app.
#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    /// Sent once, after [`Request::Start`]: libmpv and the video output are up, or why not.
    Started(Result<(), WireError>),
    /// The answer to a request: the property's text for [`Request::GetProperty`], else `None`.
    Reply {
        id: u64,
        result: Result<Option<String>, WireError>,
    },
    Event(PlayerEvent),
    /// The answer to [`Request::GetProperties`]: each property's value, `None` where mpv has
    /// none (no video, say).
    Properties {
        id: u64,
        values: Vec<Option<String>>,
    },
    /// A software-rendered frame; the payload is its pixels as a [`crate::libmpv::VideoFrame`]
    /// holds them (RGBA, opaque, tightly packed).
    Pixels {
        width: u32,
        height: u32,
    },
    /// A frame in a D3D11 texture shared through a named NT handle, which the app opens by
    /// `name` (see [`crate::libmpv::SharedFrame`]). The host keeps the texture alive while the
    /// app may still open it (`host.rs`).
    SharedHandle {
        id: u64,
        name: String,
        width: u32,
        height: u32,
    },
    /// A frame in a linear ARGB8888 dmabuf. The dmabuf's fd for `id` is sent once, before the
    /// first frame that uses it, over the fd socket (`remote.rs`); the format is always
    /// ARGB8888, so only its stride and modifier travel here. (This replaced the opaque-fd
    /// frame's `allocation_size`; app and host are the same binary, so no version field is
    /// needed to tell them apart.)
    SharedDmabuf {
        id: u64,
        stride: u32,
        modifier: u64,
        width: u32,
        height: u32,
    },
}

/// [`Error`] across the process boundary.
#[derive(Debug, Serialize, Deserialize)]
pub enum WireError {
    LibmpvUnavailable(String),
    Command { command: String, message: String },
    Closed,
    Other(String),
}

impl From<&Error> for WireError {
    fn from(err: &Error) -> Self {
        match err {
            Error::LibmpvUnavailable(reason) => WireError::LibmpvUnavailable(reason.clone()),
            Error::Command { command, message } => WireError::Command {
                command: command.clone(),
                message: message.clone(),
            },
            Error::Closed => WireError::Closed,
            other => WireError::Other(other.to_string()),
        }
    }
}

impl From<WireError> for Error {
    fn from(err: WireError) -> Self {
        match err {
            WireError::LibmpvUnavailable(reason) => Error::LibmpvUnavailable(reason),
            WireError::Command { command, message } => Error::Command { command, message },
            WireError::Closed => Error::Closed,
            WireError::Other(message) => Error::Host(message),
        }
    }
}

pub async fn write<W, T>(writer: &mut W, header: &T, payload: &[u8]) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let header = serde_json::to_vec(header).map_err(std::io::Error::other)?;
    writer.write_all(&(header.len() as u32).to_le_bytes()).await?;
    writer.write_all(&header).await?;
    writer.write_all(&(payload.len() as u32).to_le_bytes()).await?;
    writer.write_all(payload).await?;
    writer.flush().await
}

/// Reads one message. `Ok(None)` at a clean end of the stream.
pub async fn read<R, T>(reader: &mut R) -> std::io::Result<Option<(T, Vec<u8>)>>
where
    R: AsyncRead + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let Some(header) = read_block(reader, true).await? else {
        return Ok(None);
    };
    let payload = read_block(reader, false).await?.unwrap_or_default();
    let header = serde_json::from_slice(&header).map_err(std::io::Error::other)?;
    Ok(Some((header, payload)))
}

async fn read_block<R: AsyncRead + Unpin>(reader: &mut R, eof_ok: bool) -> std::io::Result<Option<Vec<u8>>> {
    let mut len = [0; 4];
    match reader.read_exact(&mut len).await {
        Ok(_) => {}
        Err(err) if eof_ok && err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(err),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_LEN {
        return Err(std::io::Error::other(format!("message of {len} bytes")));
    }
    let mut block = vec![0; len];
    reader.read_exact(&mut block).await?;
    Ok(Some(block))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Message, Request, read, write};
    use crate::PlayerEvent;
    use crate::libmpv::{Luid, VideoImport};

    #[tokio::test]
    async fn round_trip() {
        let (mut a, mut b) = tokio::io::duplex(1 << 16);
        write(&mut a, &Message::Pixels { width: 2, height: 1 }, &[1; 8])
            .await
            .unwrap();
        write(
            &mut a,
            &Message::Event(PlayerEvent::Position(Duration::from_millis(1500))),
            &[],
        )
        .await
        .unwrap();
        let request = Request::Command {
            id: 7,
            args: vec!["seek".into(), 10.into()],
        };
        write(&mut a, &request, &[]).await.unwrap();
        let ask = Request::GetProperties {
            id: 8,
            names: vec!["hwdec-current".into(), "video-params/w".into()],
        };
        write(&mut a, &ask, &[]).await.unwrap();
        let answer = Message::Properties {
            id: 8,
            values: vec![Some("d3d11va".into()), None],
        };
        write(&mut a, &answer, &[]).await.unwrap();
        let shared = Message::SharedHandle {
            id: 3,
            name: "Local\\tabbyfin-video-1-2-3".into(),
            width: 1280,
            height: 720,
        };
        write(&mut a, &shared, &[]).await.unwrap();
        let imports = [
            VideoImport::Pixels,
            VideoImport::Dmabuf {
                render_node: "/dev/dri/renderD128".into(),
            },
            VideoImport::D3d11Textures {
                adapter_luid: Luid { low: 0x1234, high: -2 },
            },
        ];
        for import in &imports {
            write(&mut a, &Request::Start { import: import.clone() }, &[])
                .await
                .unwrap();
        }
        drop(a);

        let (message, payload): (Message, _) = read(&mut b).await.unwrap().unwrap();
        assert!(matches!(message, Message::Pixels { width: 2, height: 1 }));
        assert_eq!(payload, [1; 8]);
        let (message, _): (Message, _) = read(&mut b).await.unwrap().unwrap();
        assert!(matches!(message, Message::Event(PlayerEvent::Position(p)) if p == Duration::from_millis(1500)));
        let (request, _): (Request, _) = read(&mut b).await.unwrap().unwrap();
        assert!(matches!(request, Request::Command { id: 7, .. }));
        let (request, _): (Request, _) = read(&mut b).await.unwrap().unwrap();
        assert!(matches!(request, Request::GetProperties { id: 8, ref names } if names.len() == 2));
        let (message, _): (Message, _) = read(&mut b).await.unwrap().unwrap();
        assert!(
            matches!(message, Message::Properties { id: 8, ref values } if values[0].as_deref() == Some("d3d11va") && values[1].is_none())
        );
        let (message, _): (Message, _) = read(&mut b).await.unwrap().unwrap();
        assert!(matches!(
            message,
            Message::SharedHandle { id: 3, ref name, width: 1280, height: 720 } if name == "Local\\tabbyfin-video-1-2-3"
        ));
        for import in &imports {
            let (request, _): (Request, _) = read(&mut b).await.unwrap().unwrap();
            assert!(matches!(request, Request::Start { import: read } if read == *import));
        }
        assert!(read::<_, Message>(&mut b).await.unwrap().is_none());
    }
}
