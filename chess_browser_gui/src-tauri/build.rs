use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    // 1. Only run the frontend build during release compilation
    if env::var("PROFILE").unwrap() == "release" {
        // 2. Find the directory containing package.json relative to this build.rs
        let frontend_dir = Path::new("..");
        println!("cargo:warning=Building frontend (pnpm run build)...");

        let status = Command::new("pnpm")
            .args(&["run", "build"])
            .current_dir(frontend_dir)
            .status()
            .expect("Failed to execute pnpm run build");
        if !status.success() {
            let code = match status.code() {
                Some(n) => n.to_string(),
                None => String::from("?"),
            };
            panic!("Frontend build failed with exit code {}", code);
        }
    }

    // 3. Trigger Tauri's internal build script to embed the newly built assets
    tauri_build::build();
}
