use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_SIGNAL_FRAME_LEN: usize = 1024 * 1024;
pub const MAX_RELAY_HANDSHAKE_LEN: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SignalMessage {
    #[serde(rename = "REGISTER")]
    Register {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "deviceName")]
        device_name: String,
        #[serde(rename = "osName", default)]
        os_name: String,
        #[serde(rename = "localAddrs", default)]
        local_addrs: Vec<String>,
        #[serde(default)]
        version: String,
        #[serde(rename = "authToken", default)]
        auth_token: String,
    },
    #[serde(rename = "REGISTER_ACK")]
    RegisterAck {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "publicTcpAddr")]
        public_tcp_addr: String,
        #[serde(rename = "publicUdpAddr", skip_serializing_if = "Option::is_none")]
        public_udp_addr: Option<String>,
        #[serde(rename = "udpProbePort")]
        udp_probe_port: u16,
        #[serde(rename = "relayPort")]
        relay_port: u16,
        #[serde(rename = "serverImpl")]
        server_impl: String,
    },
    #[serde(rename = "HEARTBEAT")]
    Heartbeat {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "localAddrs", default)]
        local_addrs: Vec<String>,
    },
    #[serde(rename = "HEARTBEAT_ACK")]
    HeartbeatAck {
        #[serde(rename = "publicUdpAddr", skip_serializing_if = "Option::is_none")]
        public_udp_addr: Option<String>,
        #[serde(rename = "serverTimeMs")]
        server_time_ms: u64,
    },
    #[serde(rename = "QUERY_ONLINE")]
    QueryOnline {
        #[serde(rename = "deviceIds", default)]
        device_ids: Vec<String>,
    },
    #[serde(rename = "QUERY_ONLINE_ACK")]
    QueryOnlineAck {
        #[serde(rename = "onlineDevices")]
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
        #[serde(rename = "relayPort", skip_serializing_if = "Option::is_none")]
        relay_port: Option<u16>,
        #[serde(rename = "relayToken", skip_serializing_if = "Option::is_none")]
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
    Error { message: String },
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
pub struct RelayBindRequest {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    pub role: String,
    #[serde(rename = "relayToken")]
    pub relay_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayReadyResponse {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(rename = "sessionId")]
    pub session_id: String,
}

pub fn normalize_device_id(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub fn merge_candidates(mut base: Vec<String>, extra: Option<&str>) -> Vec<String> {
    if let Some(addr) = extra {
        if !addr.is_empty() {
            base.retain(|x| x != addr);
            base.insert(0, addr.to_string());
        }
    }
    base
}
