//! Bijouterie par le MCP (ADR-0040, ADR-0043) : les outils de bijouterie sont des
//! opérations du registre de Poncelet ; un modèle connecté à Poncelet ouvert (socket
//! local, comme `poncelet-cli mcp connect`) les voit dans `tools/list` et construit une
//! bague sertie dans le document de la fenêtre, chaque pas marqué « IA ».
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};

struct Client {
    reader: BufReader<std::net::TcpStream>,
    writer: std::net::TcpStream,
    next: i64,
}

impl Client {
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        writeln!(self.writer, "{line}").expect("send");
        let mut answer = String::new();
        self.reader.read_line(&mut answer).expect("answer");
        serde_json::from_str(&answer).expect("json")
    }

    fn tool(&mut self, name: &str, args: Value) -> Value {
        self.call("tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    }
}

#[test]
fn a_model_connected_by_mcp_builds_a_set_ring_in_the_open_window() {
    let dir = std::env::temp_dir().join(format!("poncelet-mcp-bj-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let mut app = App::new(crate::demo::demo_host());
    app.shell.set_ai_roots(vec![dir.clone()]);
    app.frame(Vec::new());
    app.shell.start_ai_server_at(None).expect("server");
    let info = app.shell.ai_instance().expect("instance").clone();

    let client = std::thread::spawn(move || {
        let s = gustave_mcp::socket::connect(&info, std::time::Duration::from_secs(5))
            .expect("connect");
        let mut c = Client {
            reader: BufReader::new(s.try_clone().expect("clone")),
            writer: s,
            next: 1,
        };
        c.call(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "bijou"}}),
        );
        let tools = c.call("tools/list", json!({}));
        let mut out = vec![tools];
        out.push(c.tool("documents_create", json!({"path": "bague.gustave"})));
        out.push(c.tool(
            "design_gem_estimate",
            json!({"cut": "ovale", "length": 7, "width": 5, "material": "saphir"}),
        ));
        out.push(c.tool("design_ring", json!({"size": "54"})));
        out.push(c.tool("design_gem", json!({"cut": "round", "diameter": 5})));
        out.push(c.tool(
            "design_setting",
            json!({"gem": "Gem1", "style": "prong", "target": "Ring1"}),
        ));
        out.push(c.tool("design_gem_place", json!({"gem": "Gem1", "how": "head"})));
        out.push(c.tool("design_casting_check", json!({})));
        out
    });
    let start = std::time::Instant::now();
    while !client.is_finished() {
        app.frame(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(start.elapsed().as_secs() < 120, "client stuck");
    }
    app.frame(Vec::new());
    let out = client.join().expect("client");

    // Les outils de bijouterie sont proposés au modèle, avec leurs paramètres.
    let names: Vec<&str> = out[0]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for t in [
        "design_gem",
        "design_gem_estimate",
        "design_setting",
        "design_ring",
        "design_ring_resize",
        "design_casting_check",
    ] {
        assert!(names.contains(&t), "{t} not offered: {names:?}");
    }
    for (i, r) in out.iter().enumerate().skip(1) {
        assert_eq!(r["isError"], false, "call {i}: {r}");
    }
    assert_eq!(
        out[2]["structuredContent"]["result"]["calibrated"][0]["label"], "7×5",
        "{}",
        out[2]
    );
    // Le bijou est dans le document de la fenêtre, chaque pas d'origine « ai:mcp/bijou ».
    let doc = app.shell.host().doc();
    for name in ["Ring1", "Gem1", "Setting1"] {
        assert!(doc.by_name(name).is_some(), "{name}");
    }
    let origins: Vec<String> = doc.undo_records().map(|r| r.origin.clone()).collect();
    assert!(origins.len() >= 4, "{origins:?}");
    assert!(origins.iter().all(|o| o == "ai:mcp/bijou"), "{origins:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
