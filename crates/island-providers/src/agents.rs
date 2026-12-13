use crossbeam_channel::{Receiver, Sender};
use hmac::{Hmac, Mac};
use island_core::{
    AgentKind, AgentSession, AgentStatus, Config, IslandCommand, IslandEvent, PendingPermission,
};
use serde::Deserialize;
use sha2::Sha256;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tiny_http::{Header, Method, Response, Server};

type HmacSha256 = Hmac<Sha256>;

#[derive(Deserialize)]
struct HookPayload {
    agent: Option<String>,
    event: String,
    session_id: Option<String>,
    workspace: Option<String>,
    tool_name: Option<String>,
    summary: Option<String>,
}

pub fn spawn_agent_workers(
    hook_port: u16,
    event_tx: Sender<IslandEvent>,
    cmd_rx: Receiver<IslandCommand>,
) {
    let secret = load_or_create_token();
    let pending_replies: Arc<Mutex<HashMap<String, Sender<bool>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let hook_sessions: Arc<Mutex<HashMap<String, (AgentSession, SystemTime)>>> =
        Arc::new(Mutex::new(HashMap::new()));

    // Command responder for PermissionRequest Allow/Deny
    let replies_cmd = Arc::clone(&pending_replies);
    let tx_cmd = event_tx.clone();
    std::thread::Builder::new()
        .name("aether-agent-cmd".into())
        .spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                if let IslandCommand::AnswerPermission { request_id, allow } = cmd {
                    let tx_opt = replies_cmd.lock().ok().and_then(|mut m| m.remove(&request_id));
                    if let Some(tx) = tx_opt {
                        let _ = tx.send(allow);
                    }
                    let _ = tx_cmd.send(IslandEvent::PermissionCleared(request_id));
                }
            }
        })
        .ok();

    // Authenticated localhost HMAC hook HTTP server
    let tx_http = event_tx.clone();
    let replies_http = Arc::clone(&pending_replies);
    let hook_sess_http = Arc::clone(&hook_sessions);
    std::thread::Builder::new()
        .name("aether-agent-hook".into())
        .spawn(move || {
            let addr = format!("127.0.0.1:{hook_port}");
            let Ok(server) = Server::http(&addr) else {
                tracing::warn!("Could not bind AI hook server on {addr}");
                return;
            };
            tracing::info!("AI agent HMAC hook server listening on http://{addr}/hook");

            for mut req in server.incoming_requests() {
                let url = req.url().to_string();
                if req.method() == &Method::Get && url.starts_with("/hello") {
                    let nonce = url
                        .split("nonce=")
                        .nth(1)
                        .unwrap_or("")
                        .split('&')
                        .next()
                        .unwrap_or("");
                    let proof = compute_hmac_hex(&secret, format!("hello:{nonce}").as_bytes());
                    let body = format!("{{\"ok\":true,\"proof\":\"{proof}\"}}");
                    let _ = req.respond(Response::from_string(body).with_header(
                        Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap(),
                    ));
                    continue;
                }

                if req.method() == &Method::Post && url == "/hook" {
                    let proof_hdr = req
                        .headers()
                        .iter()
                        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("X-Aether-Proof"))
                        .map(|h| h.value.as_str().to_string())
                        .unwrap_or_default();

                    let mut body = String::new();
                    if req.as_reader().take(65536).read_to_string(&mut body).is_err() {
                        let _ = req.respond(Response::from_string("bad body").with_status_code(400));
                        continue;
                    }
                    if !verify_hmac_hex(&secret, body.as_bytes(), &proof_hdr) {
                        let _ = req.respond(Response::from_string("unauthorized").with_status_code(401));
                        continue;
                    }

                    let Ok(payload) = serde_json::from_str::<HookPayload>(&body) else {
                        let _ = req.respond(Response::from_string("invalid json").with_status_code(400));
                        continue;
                    };

                    let kind = match payload.agent.as_deref() {
                        Some("codex") => AgentKind::Codex,
                        Some("antigravity") => AgentKind::Antigravity,
                        _ => AgentKind::ClaudeCode,
                    };
                    let sid = payload.session_id.unwrap_or_else(|| "hook-default".into());
                    let ws = payload.workspace.unwrap_or_else(|| "workspace".into());

                    if payload.event == "PermissionRequest" {
                        let req_id = format!(
                            "perm-{}",
                            SystemTime::now()
                                .duration_since(SystemTime::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0)
                        );
                        let (ans_tx, ans_rx) = crossbeam_channel::bounded::<bool>(1);
                        if let Ok(mut m) = replies_http.lock() {
                            m.insert(req_id.clone(), ans_tx);
                        }
                        let _ = tx_http.send(IslandEvent::PermissionRequested(PendingPermission {
                            request_id: req_id.clone(),
                            agent: kind,
                            tool_name: payload.tool_name.unwrap_or_else(|| "Tool".into()),
                            summary: payload.summary.unwrap_or_else(|| ws.clone()),
                        }));

                        let allow = ans_rx.recv_timeout(Duration::from_secs(24)).unwrap_or(false);
                        if let Ok(mut m) = replies_http.lock() {
                            m.remove(&req_id);
                        }
                        let _ = tx_http.send(IslandEvent::PermissionCleared(req_id));
                        let behavior = if allow { "allow" } else { "deny" };
                        let resp_json = format!(
                            "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PermissionRequest\",\"decision\":{{\"behavior\":\"{behavior}\"}}}}}}"
                        );
                        let _ = req.respond(Response::from_string(resp_json).with_header(
                            Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..])
                                .unwrap(),
                        ));
                    } else {
                        let status = match payload.event.as_str() {
                            "Stop" | "SessionEnd" => AgentStatus::Done,
                            "Notification" => AgentStatus::Waiting,
                            _ => AgentStatus::Working,
                        };
                        if let Ok(mut m) = hook_sess_http.lock() {
                            m.insert(
                                sid.clone(),
                                (
                                    AgentSession {
                                        id: sid,
                                        kind,
                                        status,
                                        workspace: ws,
                                        last_action: payload
                                            .summary
                                            .or(payload.tool_name)
                                            .unwrap_or(payload.event),
                                        context_pct: None,
                                    },
                                    SystemTime::now(),
                                ),
                            );
                        }
                        let _ = req.respond(Response::from_string("{\"ok\":true}"));
                    }
                    continue;
                }

                let _ = req.respond(Response::from_string("not found").with_status_code(404));
            }
        })
        .ok();

    // JSONL transcript tail-scanner (Claude Code / Codex / Antigravity)
    std::thread::Builder::new()
        .name("aether-agent-jsonl".into())
        .spawn(move || {
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
            let mut roots = [
                TranscriptRoot::new(AgentKind::ClaudeCode, home.join(".claude").join("projects")),
                TranscriptRoot::new(AgentKind::Codex, home.join(".codex").join("sessions")),
                TranscriptRoot::new(AgentKind::Antigravity, home.join(".gemini").join("antigravity").join("brain")),
            ];
            let mut last_signature = String::new();
            let mut prev_statuses: HashMap<String, AgentStatus> = HashMap::new();
            loop {
                let mut sessions = Vec::new();
                for root in &mut roots {
                    root.scan(&mut sessions);
                }
                if let Ok(mut m) = hook_sessions.lock() {
                    m.retain(|_, (_, t)| {
                        t.elapsed().unwrap_or_default() < Duration::from_secs(600)
                    });
                    for (sess, _) in m.values() {
                        if let Some(existing) = sessions.iter_mut().find(|s| s.id == sess.id) {
                            *existing = sess.clone();
                        } else {
                            sessions.push(sess.clone());
                        }
                    }
                }
                for sess in &sessions {
                    if let Some(prev) = prev_statuses.get(&sess.id) {
                        if matches!(prev, AgentStatus::Working | AgentStatus::Waiting)
                            && sess.status == AgentStatus::Done
                        {
                            let _ = event_tx.send(IslandEvent::Toast {
                                title: format!("{} Done", sess.kind.label()),
                                body: sess.workspace.clone(),
                            });
                        }
                    }
                    prev_statuses.insert(sess.id.clone(), sess.status);
                }
                let sig = format!(
                    "{:?}",
                    sessions
                        .iter()
                        .map(|s| (&s.id, s.status as u8, &s.last_action))
                        .collect::<Vec<_>>()
                );
                if sig != last_signature {
                    last_signature = sig;
                    let _ = event_tx.send(IslandEvent::AgentsUpdated(sessions));
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })
        .ok();
}

fn load_or_create_token() -> Vec<u8> {
    let dir = Config::app_dir();
    let path = dir.join("hook.token");
    if let Ok(hex_str) = fs::read_to_string(&path) {
        if let Ok(bytes) = hex::decode(hex_str.trim()) {
            if bytes.len() >= 16 {
                return bytes;
            }
        }
    }
    let _ = fs::create_dir_all(&dir);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(42);
    let seed = format!("aether-{}-{nanos}", std::process::id());
    let token = compute_hmac_bytes(b"aether-seed", seed.as_bytes());
    let _ = fs::write(&path, hex::encode(&token));
    token
}

pub fn compute_hmac_bytes(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(msg);
    mac.finalize().into_bytes().to_vec()
}

pub fn compute_hmac_hex(key: &[u8], msg: &[u8]) -> String {
    hex::encode(compute_hmac_bytes(key, msg))
}

pub fn verify_hmac_hex(key: &[u8], msg: &[u8], hex_sig: &str) -> bool {
    let Ok(sig_bytes) = hex::decode(hex_sig.trim()) else {
        return false;
    };
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(msg);
    mac.verify_slice(&sig_bytes).is_ok()
}

struct TranscriptRoot {
    kind: AgentKind,
    path: PathBuf,
    next_scan: std::time::Instant,
    delay_secs: u64,
}

impl TranscriptRoot {
    fn new(kind: AgentKind, path: PathBuf) -> Self {
        Self { kind, path, next_scan: std::time::Instant::now(), delay_secs: 2 }
    }

    fn scan(&mut self, sessions: &mut Vec<AgentSession>) {
        let now = std::time::Instant::now();
        if now < self.next_scan { return; }
        let mut files = Vec::new();
        collect_recent_jsonl(&self.path, Duration::from_secs(20 * 60), 0, &mut files);
        // Back off only empty roots. Active sessions must still age into Done.
        self.delay_secs = if files.is_empty() { (self.delay_secs * 2).min(12) } else { 2 };
        self.next_scan = now + Duration::from_secs(self.delay_secs);
        files.sort_by(|a, b| b.1.cmp(&a.1));
        for (path, mtime) in files.into_iter().take(2) {
            if let Some(sess) = parse_transcript_tail(self.kind, &path, mtime) {
                sessions.push(sess);
            }
        }
    }
}

fn collect_recent_jsonl(
    dir: &Path,
    cutoff: Duration,
    depth: usize,
    out: &mut Vec<(PathBuf, SystemTime)>,
) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // Windows returns the type and timestamps with directory enumeration.
        // Avoid opening every file again just to ask whether it is a directory.
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            collect_recent_jsonl(&entry.path(), cutoff, depth + 1, out);
        } else if kind.is_file() && Path::new(&entry.file_name()).extension().is_some_and(|s| s == "jsonl") {
            if let Ok(meta) = entry.metadata() {
                if let Ok(mtime) = meta.modified() {
                    if mtime.elapsed().unwrap_or(Duration::MAX) <= cutoff {
                        out.push((entry.path(), mtime));
                    }
                }
            }
        }
    }
}

pub fn parse_transcript_tail(
    kind: AgentKind,
    path: &Path,
    mtime: SystemTime,
) -> Option<AgentSession> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(65_536);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;

    let last_line = buf.lines().rev().find(|l| !l.trim().is_empty())?;
    let age_secs = mtime.elapsed().unwrap_or_default().as_secs();
    let status = if age_secs <= 5 {
        AgentStatus::Working
    } else if last_line.contains("tool_use") && age_secs <= 45 {
        AgentStatus::Waiting
    } else {
        AgentStatus::Done
    };

    let workspace = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("session")
        .to_string();

    let last_action = if let Ok(v) = serde_json::from_str::<serde_json::Value>(last_line) {
        v.get("type")
            .and_then(|t| t.as_str())
            .unwrap_or("activity")
            .to_string()
    } else {
        "updated".to_string()
    };

    Some(AgentSession {
        id: path.to_string_lossy().to_string(),
        kind,
        status,
        workspace,
        last_action,
        context_pct: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_roundtrip_verifies() {
        let key = b"super-secret-token";
        let msg = br#"{"event":"Stop"}"#;
        let hex_sig = compute_hmac_hex(key, msg);
        assert!(verify_hmac_hex(key, msg, &hex_sig));
        assert!(!verify_hmac_hex(key, b"tampered", &hex_sig));
    }
}
