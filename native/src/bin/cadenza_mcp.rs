//! Console stdio MCP bridge binary for Mochy Desktop (`cadenza-mcp`).

fn main() {
    if let Err(err) = cadenza_native::run_mcp_bridge() {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
