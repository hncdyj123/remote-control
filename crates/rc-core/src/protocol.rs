use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::config::ImageQualityPreset;

pub const MAX_SIGNAL_FRAME_LEN: usize = 1024 * 1024;
pub const MAX_RELAY_FRAME_LEN: usize = 16 * 1024 * 1024;
pub const UDP_CHUNK_PAYLOAD_MAX: usize = 1120;

pub const UDP_MAGIC: [u8; 2] = *b"RC";
pub const UDP_PKT_PUNCH_PING: u8 = 1;
pub const UDP_PKT_PUNCH_PONG: u8 = 2;
pub const UDP_PKT_DATA_CHUNK: u8 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SignalMessage {
    #[serde(rename = "REGISTER")]
    Register {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "deviceName")]
        device_name: String,
        #[serde(rename = "osName")]
        os_name: String,
        #[serde(rename = "localAddrs")]
        local_addrs: Vec<String>,
        version: String,
        #[serde(rename = "authToken", default)]
        auth_token: String,
    },
    #[serde(rename = "REGISTER_ACK")]
    RegisterAck {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "publicTcpAddr", default)]
        public_tcp_addr: String,
        #[serde(rename = "publicUdpAddr", default)]
        public_udp_addr: Option<String>,
        #[serde(rename = "udpProbePort", default)]
        udp_probe_port: u16,
        #[serde(rename = "relayPort", default)]
        relay_port: u16,
        #[serde(rename = "serverImpl", default)]
        server_impl: String,
    },
    #[serde(rename = "HEARTBEAT")]
    Heartbeat {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "localAddrs")]
        local_addrs: Vec<String>,
    },
    #[serde(rename = "HEARTBEAT_ACK")]
    HeartbeatAck {
        #[serde(rename = "publicUdpAddr", default)]
        public_udp_addr: Option<String>,
        #[serde(rename = "serverTimeMs", default)]
        server_time_ms: u64,
    },
    #[serde(rename = "QUERY_ONLINE")]
    QueryOnline {
        #[serde(rename = "deviceIds")]
        device_ids: Vec<String>,
    },
    #[serde(rename = "QUERY_ONLINE_ACK")]
    QueryOnlineAck {
        #[serde(rename = "onlineDevices", default)]
        online_devices: HashMap<String, String>,
    },
    #[serde(rename = "CONNECT_REQ")]
    ConnectReq {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "fromDeviceId")]
        from_device_id: String,
        #[serde(rename = "fromDeviceName")]
        from_device_name: String,
        #[serde(rename = "targetDeviceId")]
        target_device_id: String,
        #[serde(rename = "authProof")]
        auth_proof: String,
        #[serde(rename = "controllerPublicKey")]
        controller_public_key: String,
        #[serde(rename = "controllerCandidates", default)]
        controller_candidates: Vec<String>,
        #[serde(rename = "forceRelay", default)]
        force_relay: bool,
        #[serde(rename = "sameOwner", default)]
        same_owner: bool,
    },
    #[serde(rename = "CONNECT_RESP")]
    ConnectResp {
        #[serde(rename = "sessionId")]
        session_id: String,
        accepted: bool,
        #[serde(default)]
        reason: String,
        #[serde(rename = "authType", default)]
        auth_type: String,
        #[serde(rename = "controlledDeviceId", default)]
        controlled_device_id: String,
        #[serde(rename = "controlledDeviceName", default)]
        controlled_device_name: String,
        #[serde(rename = "controlledPublicKey", default)]
        controlled_public_key: String,
        #[serde(rename = "controlledCandidates", default)]
        controlled_candidates: Vec<String>,
        #[serde(rename = "screenWidth", default)]
        screen_width: u32,
        #[serde(rename = "screenHeight", default)]
        screen_height: u32,
        #[serde(rename = "relayPort", default)]
        relay_port: Option<u16>,
        #[serde(rename = "relayToken", default)]
        relay_token: Option<String>,
    },
    #[serde(rename = "RELAY_INFO")]
    RelayInfo {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "relayPort")]
        relay_port: u16,
        #[serde(rename = "relayToken")]
        relay_token: String,
        #[serde(rename = "controllerCandidates", default)]
        controller_candidates: Vec<String>,
        #[serde(rename = "forceRelay", default)]
        force_relay: bool,
    },
    #[serde(rename = "SWITCH_RELAY")]
    SwitchRelay {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(default)]
        reason: String,
    },
    #[serde(rename = "SESSION_END")]
    SessionEnd {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(default)]
        reason: String,
    },
    #[serde(rename = "ERROR")]
    Error {
        #[serde(default)]
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum UdpProbePacket {
    #[serde(rename = "UDP_PROBE")]
    Probe {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(default)]
        ts: u64,
        #[serde(default)]
        sig: String,
    },
    #[serde(rename = "UDP_PROBE_ACK")]
    ProbeAck {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "publicUdpAddr")]
        public_udp_addr: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayHandshakePacket {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(rename = "deviceId", skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(rename = "relayToken", skip_serializing_if = "Option::is_none")]
    pub relay_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: u32,
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoTile {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub jpeg_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardFileMeta {
    pub name: String,
    pub remote_path: String,
    pub size: u64,
    pub is_dir: bool,
}

/// Encrypted payload messages exchanged inside a P2P or Relay session
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PeerMessage {
    Ping {
        sent_ms: u64,
    },
    Pong {
        sent_ms: u64,
    },
    VideoFrame {
        seq: u32,
        width: u32,
        height: u32,
        jpeg_bytes: Vec<u8>,
    },
    VideoTiles {
        seq: u32,
        frame_width: u32,
        frame_height: u32,
        tiles: Vec<VideoTile>,
    },
    PointerMove {
        norm_x: f32,
        norm_y: f32,
    },
    PointerButton {
        norm_x: f32,
        norm_y: f32,
        /// 0 = Left, 1 = Right, 2 = Middle
        button: u8,
        pressed: bool,
    },
    PointerWheel {
        delta_y: i32,
    },
    KeyAction {
        vk_code: u16,
        pressed: bool,
    },
    TextInput {
        text: String,
    },
    SendCtrlAltDel,
    LockScreen,
    SetQuality {
        preset: ImageQualityPreset,
    },
    SetFrameRate {
        max_fps: u8,
    },
    SetCursorOverlay {
        show_dot: bool,
    },
    MonitorList {
        monitors: Vec<MonitorInfo>,
        active_index: i32,
    },
    SetMonitor {
        monitor_index: i32,
    },
    SetAudioEnabled {
        enabled: bool,
    },
    AudioFrame {
        seq: u32,
        sample_rate: u32,
        channels: u16,
        adpcm_bytes: Vec<u8>,
    },
    SetVideoCodec {
        prefer_h264: bool,
    },
    VideoH264Frame {
        seq: u32,
        width: u32,
        height: u32,
        is_keyframe: bool,
        annex_b: Vec<u8>,
    },
    CodecStatus {
        codec_name: String,
        capture_backend: String,
        bitrate_kbps: u32,
    },
    LocalOwnerActive {
        active: bool,
    },
    FrameAck {
        seq: u32,
    },
    // ---- Plan A: Dual-Pane Reliable File Transfer ----
    FileListReq {
        req_id: u32,
        path: String,
    },
    FileListResp {
        req_id: u32,
        path: String,
        entries: Vec<RemoteFileEntry>,
        error: Option<String>,
    },
    FilePullReq {
        transfer_id: u32,
        remote_path: String,
        resume_offset: u64,
    },
    FilePushStart {
        transfer_id: u32,
        remote_dir: String,
        file_name: String,
        total_size: u64,
        is_clipboard_stage: bool,
        clipboard_batch_seq: Option<u32>,
    },
    FileTransferReady {
        transfer_id: u32,
        file_name: String,
        total_size: u64,
        resume_offset: u64,
        error: Option<String>,
    },
    FileChunk {
        transfer_id: u32,
        offset: u64,
        data: Vec<u8>,
    },
    FileChunkAck {
        transfer_id: u32,
        next_offset: u64,
    },
    FileTransferDone {
        transfer_id: u32,
        sha256: String,
        total_size: u64,
    },
    FileTransferResult {
        transfer_id: u32,
        ok: bool,
        message: String,
    },
    FileTransferCancel {
        transfer_id: u32,
        reason: String,
    },
    // ---- Plan B: Cross-Machine Clipboard Text & File Sync ----
    ClipboardText {
        seq: u32,
        text: String,
    },
    ClipboardFiles {
        seq: u32,
        files: Vec<ClipboardFileMeta>,
    },
    CloseSession {
        reason: String,
    },
}

const BINARY_VIDEO_FRAME_TAG: u8 = 0x01;
const BINARY_VIDEO_TILES_TAG: u8 = 0x02;
const BINARY_FILE_CHUNK_TAG: u8 = 0x03;
const BINARY_AUDIO_FRAME_TAG: u8 = 0x04;
const BINARY_VIDEO_H264_TAG: u8 = 0x05;

impl PeerMessage {
    /// Encodes `VideoFrame` (`0x01`) and `VideoTiles` (`0x02`) in compact binary format
    /// to avoid ~3.6x JSON array bloat; all other small control messages use JSON.
    pub fn encode_wire(&self) -> Result<Vec<u8>, serde_json::Error> {
        match self {
            PeerMessage::VideoFrame {
                seq,
                width,
                height,
                jpeg_bytes,
            } => {
                let mut out = Vec::with_capacity(13 + jpeg_bytes.len());
                out.push(BINARY_VIDEO_FRAME_TAG);
                out.extend_from_slice(&seq.to_be_bytes());
                out.extend_from_slice(&width.to_be_bytes());
                out.extend_from_slice(&height.to_be_bytes());
                out.extend_from_slice(jpeg_bytes);
                Ok(out)
            }
            PeerMessage::VideoTiles {
                seq,
                frame_width,
                frame_height,
                tiles,
            } => {
                let total_bytes: usize = 15
                    + tiles
                        .iter()
                        .map(|t| 12 + t.jpeg_bytes.len())
                        .sum::<usize>();
                let mut out = Vec::with_capacity(total_bytes);
                out.push(BINARY_VIDEO_TILES_TAG);
                out.extend_from_slice(&seq.to_be_bytes());
                out.extend_from_slice(&frame_width.to_be_bytes());
                out.extend_from_slice(&frame_height.to_be_bytes());
                out.extend_from_slice(&(tiles.len() as u16).to_be_bytes());
                for t in tiles {
                    out.extend_from_slice(&t.x.to_be_bytes());
                    out.extend_from_slice(&t.y.to_be_bytes());
                    out.extend_from_slice(&t.w.to_be_bytes());
                    out.extend_from_slice(&t.h.to_be_bytes());
                    out.extend_from_slice(&(t.jpeg_bytes.len() as u32).to_be_bytes());
                    out.extend_from_slice(&t.jpeg_bytes);
                }
                Ok(out)
            }
            PeerMessage::FileChunk {
                transfer_id,
                offset,
                data,
            } => {
                let mut out = Vec::with_capacity(13 + data.len());
                out.push(BINARY_FILE_CHUNK_TAG);
                out.extend_from_slice(&transfer_id.to_be_bytes());
                out.extend_from_slice(&offset.to_be_bytes());
                out.extend_from_slice(data);
                Ok(out)
            }
            PeerMessage::AudioFrame {
                seq,
                sample_rate,
                channels,
                adpcm_bytes,
            } => {
                let mut out = Vec::with_capacity(11 + adpcm_bytes.len());
                out.push(BINARY_AUDIO_FRAME_TAG);
                out.extend_from_slice(&seq.to_be_bytes());
                out.extend_from_slice(&sample_rate.to_be_bytes());
                out.extend_from_slice(&channels.to_be_bytes());
                out.extend_from_slice(adpcm_bytes);
                Ok(out)
            }
            PeerMessage::VideoH264Frame {
                seq,
                width,
                height,
                is_keyframe,
                annex_b,
            } => {
                let mut out = Vec::with_capacity(14 + annex_b.len());
                out.push(BINARY_VIDEO_H264_TAG);
                out.extend_from_slice(&seq.to_be_bytes());
                out.extend_from_slice(&width.to_be_bytes());
                out.extend_from_slice(&height.to_be_bytes());
                out.push(if *is_keyframe { 1 } else { 0 });
                out.extend_from_slice(annex_b);
                Ok(out)
            }
            _ => serde_json::to_vec(self),
        }
    }

    /// Decodes binary `VideoFrame` (`0x01`), binary `VideoTiles` (`0x02`), or JSON `PeerMessage`.
    pub fn decode_wire(bytes: &[u8]) -> Option<Self> {
        if bytes.len() >= 13 && bytes[0] == BINARY_VIDEO_FRAME_TAG {
            let seq = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let width = u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
            let height = u32::from_be_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]);
            return Some(PeerMessage::VideoFrame {
                seq,
                width,
                height,
                jpeg_bytes: bytes[13..].to_vec(),
            });
        }
        if bytes.len() >= 15 && bytes[0] == BINARY_VIDEO_TILES_TAG {
            let seq = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let frame_width = u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
            let frame_height = u32::from_be_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]);
            let count = u16::from_be_bytes([bytes[13], bytes[14]]) as usize;
            let mut pos = 15usize;
            let mut tiles = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                if pos + 12 > bytes.len() {
                    return None;
                }
                let x = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
                let y = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]);
                let w = u16::from_be_bytes([bytes[pos + 4], bytes[pos + 5]]);
                let h = u16::from_be_bytes([bytes[pos + 6], bytes[pos + 7]]);
                let len = u32::from_be_bytes([
                    bytes[pos + 8],
                    bytes[pos + 9],
                    bytes[pos + 10],
                    bytes[pos + 11],
                ]) as usize;
                pos += 12;
                if pos + len > bytes.len() {
                    return None;
                }
                tiles.push(VideoTile {
                    x,
                    y,
                    w,
                    h,
                    jpeg_bytes: bytes[pos..pos + len].to_vec(),
                });
                pos += len;
            }
            return Some(PeerMessage::VideoTiles {
                seq,
                frame_width,
                frame_height,
                tiles,
            });
        }
        if bytes.len() >= 13 && bytes[0] == BINARY_FILE_CHUNK_TAG {
            let transfer_id = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let offset = u64::from_be_bytes([
                bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11], bytes[12],
            ]);
            return Some(PeerMessage::FileChunk {
                transfer_id,
                offset,
                data: bytes[13..].to_vec(),
            });
        }
        if bytes.len() >= 11 && bytes[0] == BINARY_AUDIO_FRAME_TAG {
            let seq = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let sample_rate = u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
            let channels = u16::from_be_bytes([bytes[9], bytes[10]]);
            return Some(PeerMessage::AudioFrame {
                seq,
                sample_rate,
                channels,
                adpcm_bytes: bytes[11..].to_vec(),
            });
        }
        if bytes.len() >= 14 && bytes[0] == BINARY_VIDEO_H264_TAG {
            let seq = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let width = u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
            let height = u32::from_be_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]);
            let is_keyframe = bytes[13] != 0;
            return Some(PeerMessage::VideoH264Frame {
                seq,
                width,
                height,
                is_keyframe,
                annex_b: bytes[14..].to_vec(),
            });
        }
        serde_json::from_slice::<PeerMessage>(bytes).ok()
    }
}

pub fn session_tag_u32(session_id: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in session_id.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_video_frame_and_ack_roundtrip() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46];
        let frame = PeerMessage::VideoFrame {
            seq: 42,
            width: 1920,
            height: 1080,
            jpeg_bytes: jpeg.clone(),
        };
        let encoded = frame.encode_wire().unwrap();
        assert_eq!(encoded.len(), 13 + jpeg.len());
        match PeerMessage::decode_wire(&encoded).unwrap() {
            PeerMessage::VideoFrame {
                seq,
                width,
                height,
                jpeg_bytes,
            } => {
                assert_eq!(seq, 42);
                assert_eq!(width, 1920);
                assert_eq!(height, 1080);
                assert_eq!(jpeg_bytes, jpeg);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let ack = PeerMessage::FrameAck { seq: 42 };
        let ack_wire = ack.encode_wire().unwrap();
        match PeerMessage::decode_wire(&ack_wire).unwrap() {
            PeerMessage::FrameAck { seq } => assert_eq!(seq, 42),
            other => panic!("unexpected variant: {other:?}"),
        }

        let tiles_msg = PeerMessage::VideoTiles {
            seq: 43,
            frame_width: 1920,
            frame_height: 1080,
            tiles: vec![
                VideoTile {
                    x: 128,
                    y: 256,
                    w: 256,
                    h: 128,
                    jpeg_bytes: jpeg.clone(),
                },
                VideoTile {
                    x: 0,
                    y: 0,
                    w: 128,
                    h: 128,
                    jpeg_bytes: vec![1, 2, 3, 4],
                },
            ],
        };
        let tiles_wire = tiles_msg.encode_wire().unwrap();
        match PeerMessage::decode_wire(&tiles_wire).unwrap() {
            PeerMessage::VideoTiles {
                seq,
                frame_width,
                frame_height,
                tiles,
            } => {
                assert_eq!(seq, 43);
                assert_eq!(frame_width, 1920);
                assert_eq!(frame_height, 1080);
                assert_eq!(tiles.len(), 2);
                assert_eq!(tiles[0].x, 128);
                assert_eq!(tiles[0].w, 256);
                assert_eq!(tiles[0].jpeg_bytes, jpeg);
                assert_eq!(tiles[1].jpeg_bytes, vec![1, 2, 3, 4]);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let chunk = PeerMessage::FileChunk {
            transfer_id: 99,
            offset: 65536,
            data: vec![0xDE, 0xAD, 0xBE, 0xEF],
        };
        let chunk_wire = chunk.encode_wire().unwrap();
        assert_eq!(chunk_wire.len(), 13 + 4);
        match PeerMessage::decode_wire(&chunk_wire).unwrap() {
            PeerMessage::FileChunk {
                transfer_id,
                offset,
                data,
            } => {
                assert_eq!(transfer_id, 99);
                assert_eq!(offset, 65536);
                assert_eq!(data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let audio = PeerMessage::AudioFrame {
            seq: 7,
            sample_rate: 24000,
            channels: 1,
            adpcm_bytes: vec![1, 2, 3, 4, 5, 6],
        };
        let audio_wire = audio.encode_wire().unwrap();
        assert_eq!(audio_wire.len(), 11 + 6);
        match PeerMessage::decode_wire(&audio_wire).unwrap() {
            PeerMessage::AudioFrame {
                seq,
                sample_rate,
                channels,
                adpcm_bytes,
            } => {
                assert_eq!((seq, sample_rate, channels), (7, 24000, 1));
                assert_eq!(adpcm_bytes, vec![1, 2, 3, 4, 5, 6]);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let h264 = PeerMessage::VideoH264Frame {
            seq: 9,
            width: 1920,
            height: 1080,
            is_keyframe: true,
            annex_b: vec![0, 0, 0, 1, 0x67, 0x42],
        };
        let h264_wire = h264.encode_wire().unwrap();
        assert_eq!(h264_wire.len(), 14 + 6);
        match PeerMessage::decode_wire(&h264_wire).unwrap() {
            PeerMessage::VideoH264Frame {
                seq,
                width,
                height,
                is_keyframe,
                annex_b,
            } => {
                assert_eq!((seq, width, height, is_keyframe), (9, 1920, 1080, true));
                assert_eq!(annex_b, vec![0, 0, 0, 1, 0x67, 0x42]);
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }
}
