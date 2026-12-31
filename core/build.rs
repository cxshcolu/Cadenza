use std::fs;
use std::path::Path;

fn main() {
    let env_path = Path::new("../.env");
    println!("cargo:rerun-if-changed=../.env");
    if let Ok(contents) = fs::read_to_string(env_path) {
        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                if matches!(
                    key,
                    "GOOGLE_DESKTOP_CLIENT_ID"
                        | "GOOGLE_DESKTOP_CLIENT_SECRET"
                        | "SUPABASE_URL"
                        | "SUPABASE_ANON_KEY"
                        | "DISCORD_CLIENT_ID"
                ) && !val.is_empty()
                {
                    println!("cargo:rustc-env={key}={val}");
                }
            }
        }
    }
}
