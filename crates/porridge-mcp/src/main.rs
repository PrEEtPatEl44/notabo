//! `porridge-mcp`: stdio MCP server for Claude and other agents.
//!
//!     porridge-mcp [--db <path to porridge.db>]
//!
//! Add to Claude Code: `claude mcp add porridge -- /path/to/porridge-mcp`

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
                    "porridge-mcp [--db <path>]: read-only MCP server over your Porridge meetings"
                );
                return;
            }
            other => {
                eprintln!("porridge-mcp: unknown argument {other:?}");
                std::process::exit(2);
            }
        }
    }
    let Some(db) = db.or_else(porridge_mcp::default_db_path) else {
        eprintln!("porridge-mcp: couldn't find the Porridge database; pass --db <path>");
        std::process::exit(2);
    };
    // stdout carries the protocol; anything for humans goes to stderr.
    eprintln!("porridge-mcp: reading {}", db.display());
    let server = match porridge_mcp::Porridge::new(db).serve(stdio()).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("porridge-mcp: {e}");
            std::process::exit(1);
        }
    };
    let _ = server.waiting().await;
}
