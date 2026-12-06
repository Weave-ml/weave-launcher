use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub id: String,
    pub online: bool,
    pub players_online: i64,
    pub players_max: i64,
    pub version: String,
    pub motd: String,
    pub latency_ms: u64,
    pub favicon: Option<String>,
    pub error: Option<String>,
}

fn write_varint(buf: &mut Vec<u8>, mut value: i32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value = ((value as u32) >> 7) as i32;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn read_varint<R: Read>(reader: &mut R) -> std::io::Result<i32> {
    let mut result: i32 = 0;
    let mut shift = 0;
    loop {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte)?;
        result |= ((byte[0] & 0x7f) as i32) << shift;
        if byte[0] & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift > 35 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "varint too long",
            ));
        }
    }
}

fn write_string(buf: &mut Vec<u8>, value: &str) {
    write_varint(buf, value.len() as i32);
    buf.extend_from_slice(value.as_bytes());
}

/// Resolves _minecraft._tcp SRV records through DNS-over-HTTPS so servers that
/// rely on SRV (very common) connect to the right host and port.
fn resolve_srv(host: &str, default_port: u16) -> (String, u16) {
    let query = format!("_minecraft._tcp.{host}");
    let url = format!("https://dns.google/resolve?name={query}&type=SRV");
    let response = ureq_blocking_get(&url);
    let Ok(body) = response else {
        return (host.to_string(), default_port);
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
        return (host.to_string(), default_port);
    };
    let Some(answers) = json.get("Answer").and_then(|a| a.as_array()) else {
        return (host.to_string(), default_port);
    };
    let mut best: Option<(u16, String, u16)> = None;
    for answer in answers {
        if answer.get("type").and_then(|t| t.as_u64()) != Some(33) {
            continue;
        }
        let Some(data) = answer.get("data").and_then(|d| d.as_str()) else {
            continue;
        };
        // "priority weight port target."
        let parts: Vec<&str> = data.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let priority = parts[0].parse::<u16>().unwrap_or(0);
        let port = parts[2].parse::<u16>().unwrap_or(default_port);
        let target = parts[3].trim_end_matches('.').to_string();
        if best.as_ref().map(|(p, _, _)| priority < *p).unwrap_or(true) {
            best = Some((priority, target, port));
        }
    }
    match best {
        Some((_, target, port)) => (target, port),
        None => (host.to_string(), default_port),
    }
}

/// Minimal blocking HTTPS GET (dns.google answers plain JSON).
fn ureq_blocking_get(url: &str) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| e.to_string())?;
    let text = client
        .get(url)
        .header("Accept", "application/dns-json")
        .send()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;
    Ok(text)
}

fn flatten_chat(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(items) => items.iter().map(flatten_chat).collect(),
        serde_json::Value::Object(map) => {
            let mut text = String::new();
            if let Some(t) = map.get("text").and_then(|v| v.as_str()) {
                text.push_str(t);
            }
            if let Some(extra) = map.get("extra") {
                text.push_str(&flatten_chat(extra));
            }
            text
        }
        _ => String::new(),
    }
}

fn strip_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

pub fn query(address: &str) -> ServerStatus {
    let mut status = ServerStatus::default();
    let started = Instant::now();
    let (host, port) = {
        // address may be "host", "host:port", or "host:port" with extra path
        let trimmed = address.trim();
        if let Some((h, p)) = trimmed.rsplit_once(':') {
            match p.parse::<u16>() {
                Ok(port) => (h.to_string(), port),
                Err(_) => (trimmed.to_string(), 25565),
            }
        } else {
            (trimmed.to_string(), 25565)
        }
    };
    let host = host.trim().to_string();
    if host.is_empty() {
        status.error = Some("Server address is empty".into());
        return status;
    }

    let (target, port) = resolve_srv(&host, port);
    let addrs: Vec<SocketAddr> = match (target.as_str(), port).to_socket_addrs() {
        Ok(iter) => iter.collect(),
        Err(e) => {
            status.error = Some(format!("could not resolve {target}: {e}"));
            return status;
        }
    };
    let Some(addr) = addrs.first().copied() else {
        status.error = Some("host did not resolve".into());
        return status;
    };

    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4));
    let mut stream = match stream {
        Ok(stream) => stream,
        Err(e) => {
            status.error = Some(format!("connection failed: {e}"));
            return status;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    // handshake
    let mut handshake = Vec::new();
    write_varint(&mut handshake, 0x00);
    write_varint(&mut handshake, 767); // protocol version; servers accept any for status
    write_string(&mut handshake, &host);
    handshake.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake, 1); // next state: status

    let mut packet = Vec::new();
    let handshake_length = handshake.len() as i32;
    write_varint(&mut packet, handshake_length);
    packet.extend_from_slice(&handshake);
    if stream.write_all(&packet).is_err() {
        status.error = Some("connection closed during handshake".into());
        return status;
    }

    // status request
    let request = [0x01u8, 0x00];
    if stream.write_all(&request).is_err() {
        status.error = Some("connection closed during status request".into());
        return status;
    }

    let length = match read_varint(&mut stream) {
        Ok(length) if length > 0 && length < 2_000_000 => length,
        Ok(_) => {
            status.error = Some("server sent an empty response".into());
            return status;
        }
        Err(e) => {
            status.error = Some(format!("no status response: {e}"));
            return status;
        }
    };
    let mut body = vec![0u8; length as usize];
    if let Err(e) = stream.read_exact(&mut body) {
        status.error = Some(format!("truncated status response: {e}"));
        return status;
    }
    status.latency_ms = started.elapsed().as_millis() as u64;

    let mut cursor = std::io::Cursor::new(&body);
    let _packet_id = read_varint(&mut cursor).unwrap_or(0);
    let string_len = match read_varint(&mut cursor) {
        Ok(len) if len > 0 && len < length => len as usize,
        _ => {
            status.error = Some("unexpected status payload".into());
            return status;
        }
    };
    let start = cursor.position() as usize;
    let end = (start + string_len).min(body.len());
    let json_text = String::from_utf8_lossy(&body[start..end]).to_string();
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&json_text) else {
        status.error = Some("invalid status json".into());
        return status;
    };

    status.online = true;
    status.version = json
        .get("version")
        .and_then(|v| v.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(players) = json.get("players") {
        status.players_online = players.get("online").and_then(|v| v.as_i64()).unwrap_or(0);
        status.players_max = players.get("max").and_then(|v| v.as_i64()).unwrap_or(0);
    }
    status.motd = json
        .get("description")
        .map(flatten_chat)
        .map(|text| strip_colors(&text))
        .unwrap_or_default();
    status.favicon = json
        .get("favicon")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    status
}

pub fn query_many(addresses: Vec<(String, String)>) -> Vec<ServerStatus> {
    addresses
        .into_iter()
        .map(|(id, address)| {
            let mut status = query(&address);
            status.id = id;
            status
        })
        .collect()
}
