//! Native Messaging host executable (`mypasskey-native-host`) spawned by Chrome, Edge,
//! and Firefox to bridge browser extension requests to the running MyPassKey desktop app.
//!
//! Speaks standard Chrome/Edge/Firefox 4-byte little-endian length-prefixed JSON on
//! `stdin`/`stdout` and authenticates to the local loopback bridge using the per-session
//! 256-bit token in `%APPDATA%\MyPassKey\native_bridge.json`.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use mypasskey::native_messaging::{
    bridge_endpoint_path, read_native_message, write_native_message, BridgeEndpoint,
    BridgeWireRequest, ExtensionRequest, ExtensionResponse,
};
use zeroize::{Zeroize, Zeroizing};

const BRIDGE_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const BRIDGE_IO_TIMEOUT: Duration = Duration::from_secs(5);

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    loop {
        let mut raw_msg = match read_native_message(&mut reader) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break, // Clean browser disconnect (EOF)
            Err(err) => {
                let resp = ExtensionResponse::err(
                    "invalid_frame",
                    format!("Malformed Native Messaging frame: {err}"),
                );
                let _ = write_response(&mut writer, &resp);
                break;
            }
        };

        let mut response = handle_raw_request(&raw_msg);
        raw_msg.zeroize();

        let write_ok = write_response(&mut writer, &response).is_ok();
        response.zeroize();
        if !write_ok {
            break;
        }
    }
}

fn handle_raw_request(raw_msg: &[u8]) -> ExtensionResponse {
    let mut req: ExtensionRequest = match serde_json::from_slice(raw_msg) {
        Ok(r) => r,
        Err(err) => {
            return ExtensionResponse::err(
                "invalid_request",
                format!("Could not parse extension request: {err}"),
            );
        }
    };

    let response = forward_to_desktop_bridge(&req);
    req.zeroize();
    response
}

fn forward_to_desktop_bridge(request: &ExtensionRequest) -> ExtensionResponse {
    let Some(path) = bridge_endpoint_path() else {
        return ExtensionResponse::err(
            "config_unavailable",
            "Could not locate MyPassKey application data directory.",
        );
    };

    let Ok(raw_cfg) = fs::read_to_string(&path).map(Zeroizing::new) else {
        return ExtensionResponse::err(
            "app_not_running",
            "MyPassKey is not running or Browser Extension integration is disabled. Open MyPassKey → Settings → Browser extension to enable it.",
        );
    };

    let Ok(mut endpoint) = serde_json::from_str::<BridgeEndpoint>(&raw_cfg) else {
        return ExtensionResponse::err(
            "bridge_corrupt",
            "MyPassKey bridge descriptor is invalid. Restart MyPassKey.",
        );
    };

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, BRIDGE_CONNECT_TIMEOUT) else {
        endpoint.zeroize();
        return ExtensionResponse::err(
            "app_not_running",
            "Could not reach MyPassKey. Make sure MyPassKey is open and Browser Extension integration is enabled.",
        );
    };

    let _ = stream.set_read_timeout(Some(BRIDGE_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(BRIDGE_IO_TIMEOUT));

    let wire = BridgeWireRequest {
        token: endpoint.token.clone(),
        request: request.clone(),
    };
    endpoint.zeroize();

    let mut wire_bytes = match serde_json::to_vec(&wire) {
        Ok(b) => b,
        Err(err) => {
            return ExtensionResponse::err(
                "encode_error",
                format!("Failed to encode bridge request: {err}"),
            );
        }
    };

    let write_res = write_native_message(&mut stream, &wire_bytes);
    wire_bytes.zeroize();
    if let Err(err) = write_res {
        return ExtensionResponse::err(
            "bridge_io",
            format!("Failed to send request to MyPassKey: {err}"),
        );
    }

    let mut resp_bytes = match read_native_message(&mut stream) {
        Ok(Some(b)) => b,
        Ok(None) => {
            return ExtensionResponse::err(
                "bridge_closed",
                "MyPassKey closed the bridge connection before replying.",
            );
        }
        Err(err) => {
            return ExtensionResponse::err(
                "bridge_timeout",
                format!("Timed out waiting for MyPassKey: {err}"),
            );
        }
    };

    let parsed = match serde_json::from_slice::<ExtensionResponse>(&resp_bytes) {
        Ok(r) => r,
        Err(err) => ExtensionResponse::err(
            "bridge_decode",
            format!("Invalid response from MyPassKey: {err}"),
        ),
    };
    resp_bytes.zeroize();
    parsed
}

fn write_response<W: io::Write>(writer: &mut W, response: &ExtensionResponse) -> io::Result<()> {
    let mut payload =
        serde_json::to_vec(response).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let res = write_native_message(writer, &payload);
    payload.zeroize();
    res
}
