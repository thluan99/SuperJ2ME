use std::any::Any;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use superj2me_cldc::io::{DataInputPayload, InputStreamPayload, OutputStreamPayload};
use superj2me_vm::Vm;
use superj2me_vm::error::VmError;
use superj2me_vm::heap::NativePayload;
use superj2me_vm::value::Value;

pub enum ConnectionKind {
    Socket(Arc<Mutex<TcpStream>>),
    Http {
        status_code: i32,
        status_message: String,
        body: Vec<u8>,
    },
    Stub,
}

pub struct ConnectionPayload {
    pub url: String,
    pub kind: ConnectionKind,
}

impl NativePayload for ConnectionPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn open_http_get(url: &str) -> (i32, String, Vec<u8>) {
    let stripped = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let (host_port, path) = match stripped.find('/') {
        Some(i) => (&stripped[..i], &stripped[i..]),
        None => (stripped, "/"),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(80)),
        None => (host_port, 80),
    };

    let Ok(mut stream) = TcpStream::connect((host, port)) else {
        return (503, "Service Unavailable".into(), Vec::new());
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: SuperJ2ME/1.0\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return (500, "Write Error".into(), Vec::new());
    }

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    if let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        let header_str = String::from_utf8_lossy(&raw[..split]);
        let first_line = header_str.lines().next().unwrap_or("");
        let mut parts = first_line.splitn(3, ' ');
        let _proto = parts.next();
        let code = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(200);
        let msg = parts.next().unwrap_or("OK").to_string();
        let body = raw[split + 4..].to_vec();
        (code, msg, body)
    } else {
        (200, "OK".into(), raw)
    }
}

pub fn register_net(vm: &mut Vm) {
    let n = &mut vm.natives;

    // --- Connector.open ---
    for desc in [
        "(Ljava/lang/String;)Ljavax/microedition/io/Connection;",
        "(Ljava/lang/String;I)Ljavax/microedition/io/Connection;",
        "(Ljava/lang/String;IZ)Ljavax/microedition/io/Connection;",
    ] {
        n.register("javax/microedition/io/Connector", "open", desc, |vm, args| {
            let url = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_string();
            vm.stdout.push(format!("[Connector.open] {url}"));

            let (cls, payload) = if let Some(addr) = url.strip_prefix("socket://") {
                let stream = TcpStream::connect(addr)
                    .map_err(|e| VmError::Internal(format!("IOException: connect {addr}: {e}")))?;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                (
                    "javax/microedition/io/SocketConnection",
                    ConnectionPayload {
                        url,
                        kind: ConnectionKind::Socket(Arc::new(Mutex::new(stream))),
                    },
                )
            } else if url.starts_with("http://") || url.starts_with("https://") {
                let (status_code, status_message, body) = open_http_get(&url);
                (
                    "javax/microedition/io/HttpConnection",
                    ConnectionPayload {
                        url,
                        kind: ConnectionKind::Http {
                            status_code,
                            status_message,
                            body,
                        },
                    },
                )
            } else if url.starts_with("sms://") {
                (
                    "javax/wireless/messaging/MessageConnection",
                    ConnectionPayload {
                        url,
                        kind: ConnectionKind::Stub,
                    },
                )
            } else {
                (
                    "javax/microedition/io/Connection",
                    ConnectionPayload {
                        url,
                        kind: ConnectionKind::Stub,
                    },
                )
            };

            let id = vm.heap.alloc_native(cls, payload);
            Ok(Some(Value::Ref(Some(id))))
        });
    }

    // --- Connection / InputConnection / OutputConnection / SocketConnection / HttpConnection ---
    for cls in [
        "javax/microedition/io/Connection",
        "javax/microedition/io/StreamConnection",
        "javax/microedition/io/SocketConnection",
        "javax/microedition/io/HttpConnection",
        "javax/microedition/io/InputConnection",
        "javax/microedition/io/OutputConnection",
        "javax/wireless/messaging/MessageConnection",
    ] {
        n.register(cls, "close", "()V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            if let Some(conn) = vm.heap.get_native_mut::<ConnectionPayload>(this) {
                if let ConnectionKind::Socket(sock) = &conn.kind {
                    if let Ok(s) = sock.lock() {
                        let _ = s.shutdown(std::net::Shutdown::Both);
                    }
                }
                conn.kind = ConnectionKind::Stub;
            }
            Ok(None)
        });

        n.register(
            cls,
            "openInputStream",
            "()Ljava/io/InputStream;",
            |vm, args| {
                let this = args[0].as_non_null_ref()?;
                let payload = match vm.heap.get_native::<ConnectionPayload>(this) {
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Socket(sock),
                        ..
                    }) => InputStreamPayload::from_socket(Arc::clone(sock)),
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Http { body, .. },
                        ..
                    }) => InputStreamPayload::new(body.clone()),
                    _ => InputStreamPayload::new(Vec::new()),
                };
                let id = vm.heap.alloc_native("java/io/InputStream", payload);
                Ok(Some(Value::Ref(Some(id))))
            },
        );

        n.register(
            cls,
            "openDataInputStream",
            "()Ljava/io/DataInputStream;",
            |vm, args| {
                let this = args[0].as_non_null_ref()?;
                let payload = match vm.heap.get_native::<ConnectionPayload>(this) {
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Socket(sock),
                        ..
                    }) => InputStreamPayload::from_socket(Arc::clone(sock)),
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Http { body, .. },
                        ..
                    }) => InputStreamPayload::new(body.clone()),
                    _ => InputStreamPayload::new(Vec::new()),
                };
                let inner = vm.heap.alloc_native("java/io/InputStream", payload);
                let dis = vm
                    .heap
                    .alloc_native("java/io/DataInputStream", DataInputPayload { inner });
                Ok(Some(Value::Ref(Some(dis))))
            },
        );

        n.register(
            cls,
            "openOutputStream",
            "()Ljava/io/OutputStream;",
            |vm, args| {
                let this = args[0].as_non_null_ref()?;
                let payload = match vm.heap.get_native::<ConnectionPayload>(this) {
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Socket(sock),
                        ..
                    }) => OutputStreamPayload::from_socket(Arc::clone(sock)),
                    _ => OutputStreamPayload::new(None),
                };
                let id = vm.heap.alloc_native("java/io/OutputStream", payload);
                Ok(Some(Value::Ref(Some(id))))
            },
        );

        n.register(
            cls,
            "openDataOutputStream",
            "()Ljava/io/DataOutputStream;",
            |vm, args| {
                let this = args[0].as_non_null_ref()?;
                let payload = match vm.heap.get_native::<ConnectionPayload>(this) {
                    Some(ConnectionPayload {
                        kind: ConnectionKind::Socket(sock),
                        ..
                    }) => OutputStreamPayload::from_socket(Arc::clone(sock)),
                    _ => OutputStreamPayload::new(None),
                };
                let inner = vm.heap.alloc_native("java/io/OutputStream", payload);
                let dos = vm.heap.alloc_native(
                    "java/io/DataOutputStream",
                    OutputStreamPayload::new(Some(inner)),
                );
                Ok(Some(Value::Ref(Some(dos))))
            },
        );
    }

    // --- HttpConnection specifics ---
    n.register(
        "javax/microedition/io/HttpConnection",
        "getResponseCode",
        "()I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let code = match vm.heap.get_native::<ConnectionPayload>(this) {
                Some(ConnectionPayload {
                    kind: ConnectionKind::Http { status_code, .. },
                    ..
                }) => *status_code,
                _ => 200,
            };
            Ok(Some(Value::Int(code)))
        },
    );
    n.register(
        "javax/microedition/io/HttpConnection",
        "getResponseMessage",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let msg = match vm.heap.get_native::<ConnectionPayload>(this) {
                Some(ConnectionPayload {
                    kind: ConnectionKind::Http { status_message, .. },
                    ..
                }) => status_message.clone(),
                _ => "OK".to_string(),
            };
            let id = vm.heap.alloc_string(msg);
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    // --- Wireless Messaging (SMS safe stubs) ---
    n.register(
        "javax/wireless/messaging/MessageConnection",
        "newMessage",
        "(Ljava/lang/String;)Ljavax/wireless/messaging/Message;",
        |vm, _| {
            let id = vm.heap.alloc_instance("javax/wireless/messaging/TextMessage");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/wireless/messaging/MessageConnection",
        "send",
        "(Ljavax/wireless/messaging/Message;)V",
        |_vm, _| Ok(None),
    );
    for cls in [
        "javax/wireless/messaging/Message",
        "javax/wireless/messaging/TextMessage",
    ] {
        n.register(cls, "setAddress", "(Ljava/lang/String;)V", |_vm, _| Ok(None));
        n.register(cls, "setPayloadText", "(Ljava/lang/String;)V", |_vm, _| Ok(None));
    }
}
