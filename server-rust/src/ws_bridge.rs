//! Zero-dependency RFC 6455 WebSocket-to-TCP framed bridge for `/ws/signal` and `/ws/relay`.
//!
//! Translates 1 WebSocket message <-> 1 length-prefixed (`[u32 BE len][payload]`) TCP frame
//! against the server's local signaling (`signal_port`) or relay (`relay_port`) listener.

use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing::{info, warn};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

enum WsIncoming {
    Message { opcode: u8, payload: Vec<u8> },
    Ping(Vec<u8>),
    Pong,
    Close,
}

/// Computes RFC 6455 `Sec-WebSocket-Accept = base64(sha1(key + GUID))`.
pub fn compute_ws_accept(sec_ws_key: &str) -> String {
    let mut input = Vec::with_capacity(sec_ws_key.len() + WS_GUID.len());
    input.extend_from_slice(sec_ws_key.trim().as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    let digest = sha1_digest(&input);
    base64_encode(&digest)
}

/// Upgrades an already-parsed HTTP request stream to WebSocket and bridges it
/// bidirectionally to `127.0.0.1:<target_port>` using 4-byte BE length framing.
pub async fn upgrade_and_bridge(
    mut ws_stream: TcpStream,
    peer_addr: SocketAddr,
    sec_ws_key: &str,
    target_port: u16,
    max_frame_len: usize,
    send_as_text: bool,
    label: &'static str,
) -> std::io::Result<()> {
    let _ = ws_stream.set_nodelay(true);
    let backend_addr = format!("127.0.0.1:{target_port}");
    let tcp_stream = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect(&backend_addr),
    )
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "local bridge connect timeout"))??;
    let _ = tcp_stream.set_nodelay(true);

    let accept = compute_ws_accept(sec_ws_key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    ws_stream.write_all(resp.as_bytes()).await?;
    ws_stream.flush().await?;

    info!("WebSocket bridge [{}] established for {} -> {}", label, peer_addr, backend_addr);

    let (mut ws_read, ws_write) = ws_stream.into_split();
    let ws_write = std::sync::Arc::new(tokio::sync::Mutex::new(ws_write));
    let (mut tcp_read, mut tcp_write) = tcp_stream.into_split();

    let ws_write_for_pong = ws_write.clone();
    let ws_to_tcp = async move {
        loop {
            match read_ws_message(&mut ws_read, max_frame_len).await {
                Ok(Some(WsIncoming::Message { payload, .. })) => {
                    if payload.len() > max_frame_len {
                        break;
                    }
                    let len_buf = (payload.len() as u32).to_be_bytes();
                    if tcp_write.write_all(&len_buf).await.is_err()
                        || tcp_write.write_all(&payload).await.is_err()
                        || tcp_write.flush().await.is_err()
                    {
                        break;
                    }
                }
                Ok(Some(WsIncoming::Ping(data))) => {
                    let mut w = ws_write_for_pong.lock().await;
                    if write_ws_frame(&mut *w, 0x0A, &data).await.is_err() {
                        break;
                    }
                }
                Ok(Some(WsIncoming::Pong)) => {}
                Ok(Some(WsIncoming::Close)) | Ok(None) => {
                    let mut w = ws_write_for_pong.lock().await;
                    let _ = write_ws_frame(&mut *w, 0x08, &[]).await;
                    break;
                }
                Err(_) => break,
            }
        }
        let _ = tcp_write.shutdown().await;
    };

    let ws_write_for_tcp = ws_write.clone();
    let out_opcode: u8 = if send_as_text { 0x01 } else { 0x02 };
    let tcp_to_ws = async move {
        let mut len_buf = [0u8; 4];
        loop {
            if tcp_read.read_exact(&mut len_buf).await.is_err() {
                break;
            }
            let len = u32::from_be_bytes(len_buf) as usize;
            if len == 0 || len > max_frame_len {
                break;
            }
            let mut payload = vec![0u8; len];
            if tcp_read.read_exact(&mut payload).await.is_err() {
                break;
            }
            let mut w = ws_write_for_tcp.lock().await;
            if write_ws_frame(&mut *w, out_opcode, &payload).await.is_err() {
                break;
            }
        }
        let mut w = ws_write_for_tcp.lock().await;
        let _ = write_ws_frame(&mut *w, 0x08, &[]).await;
    };

    tokio::select! {
        _ = ws_to_tcp => {},
        _ = tcp_to_ws => {},
    }

    warn!("WebSocket bridge [{}] closed for {}", label, peer_addr);
    Ok(())
}

async fn read_ws_message<R: AsyncReadExt + Unpin>(
    reader: &mut R,
    max_frame_len: usize,
) -> std::io::Result<Option<WsIncoming>> {
    let mut assembled = Vec::new();
    let mut first_opcode: Option<u8> = None;

    loop {
        let mut hdr = [0u8; 2];
        match reader.read_exact(&mut hdr).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }

        let fin = (hdr[0] & 0x80) != 0;
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let mut payload_len = (hdr[1] & 0x7F) as u64;

        if payload_len == 126 {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext).await?;
            payload_len = u16::from_be_bytes(ext) as u64;
        } else if payload_len == 127 {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext).await?;
            payload_len = u64::from_be_bytes(ext);
        }

        if payload_len as usize > max_frame_len
            || assembled.len().saturating_add(payload_len as usize) > max_frame_len
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ws frame too large",
            ));
        }

        let mask_key = if masked {
            let mut m = [0u8; 4];
            reader.read_exact(&mut m).await?;
            Some(m)
        } else {
            None
        };

        let mut data = vec![0u8; payload_len as usize];
        if !data.is_empty() {
            reader.read_exact(&mut data).await?;
            if let Some(mask) = mask_key {
                for (i, b) in data.iter_mut().enumerate() {
                    *b ^= mask[i & 3];
                }
            }
        }

        match opcode {
            0x08 => return Ok(Some(WsIncoming::Close)),
            0x09 => return Ok(Some(WsIncoming::Ping(data))),
            0x0A => return Ok(Some(WsIncoming::Pong)),
            0x01 | 0x02 => {
                first_opcode = Some(opcode);
                if fin {
                    return Ok(Some(WsIncoming::Message {
                        opcode,
                        payload: data,
                    }));
                }
                assembled.extend_from_slice(&data);
            }
            0x00 => {
                assembled.extend_from_slice(&data);
                if fin {
                    return Ok(Some(WsIncoming::Message {
                        opcode: first_opcode.unwrap_or(0x02),
                        payload: assembled,
                    }));
                }
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "unsupported ws opcode",
                ));
            }
        }
    }
}

async fn write_ws_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(10);
    header.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        header.push(len as u8);
    } else if len <= 65535 {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    writer.write_all(&header).await?;
    if !payload.is_empty() {
        writer.write_all(payload).await?;
    }
    writer.flush().await
}

// ============================================================================
// Minimal RFC 3174 SHA-1 + RFC 4648 Base64 (used strictly for RFC 6455 handshake)
// ============================================================================
fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6455_accept_vector_matches() {
        // Official RFC 6455 Section 1.3 test vector
        assert_eq!(
            compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[tokio::test]
    async fn ws_frame_write_and_masked_read_roundtrip() {
        let mut buf = Vec::new();
        let payload = b"hello-websocket-bridge";
        write_ws_frame(&mut buf, 0x02, payload).await.unwrap();
        let mut cursor = std::io::Cursor::new(buf);
        match read_ws_message(&mut cursor, 1024).await.unwrap().unwrap() {
            WsIncoming::Message { opcode, payload: p } => {
                assert_eq!(opcode, 0x02);
                assert_eq!(p, payload);
            }
            _ => panic!("expected data message"),
        }
    }
}
