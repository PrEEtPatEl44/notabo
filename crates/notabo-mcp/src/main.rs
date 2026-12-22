//! `notabo-mcp`: stdio MCP server for Claude and other agents.
//!
//!     notabo-mcp [--db <path to porridge.db>]
//!
//! Add to Claude Code: `claude mcp add notabo -- /path/to/notabo-mcp`

use rmcp::{ServiceExt, transport::stdio};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let mut db = std::env::var_os("PORRIDGE_DB").map(Into::into);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--db" => db = args.next().map(Into::into),
            "-h" | "--help" => {
                println!(
                    "notabo-mcp [--db <path>]: read-only MCP server over your Notabo meetings"
                );
                return;
            }
            other => {
                eprintln!("notabo-mcp: unknown argument {other:?}");
                std::process::exit(2);
            }
        }
    }
    let Some(db) = db.or_else(notabo_mcp::default_db_path) else {
        eprintln!("notabo-mcp: couldn't find the Notabo database; pass --db <path>");
        std::process::exit(2);
    };
    // stdout carries the protocol; anything for humans goes to stderr.
    eprintln!("notabo-mcp: reading {}", db.display());
    let server = match notabo_mcp::Notabo::new(db).serve(stdio()).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("notabo-mcp: {e}");
            std::process::exit(1);
        }
    };
    let _ = server.waiting().await;
}
