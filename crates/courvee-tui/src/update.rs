use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;

const REPO: &str = "Kodjaoglanian/courvee-notes";

pub async fn self_update() -> Result<()> {
    let os = match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "darwin",
        "windows" => "windows",
        other => return Err(anyhow!("Unsupported OS for self-update: {other}")),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => return Err(anyhow!("Unsupported architecture for self-update: {other}")),
    };

    let asset = if os == "windows" {
        format!("courvee-notes-{os}-{arch}.exe")
    } else {
        format!("courvee-notes-{os}-{arch}")
    };

    let base_url = format!("https://github.com/{REPO}/releases/latest/download");
    let client = reqwest::Client::builder()
        .user_agent(format!("courvee-notes/{}", env!("CARGO_PKG_VERSION")))
        .build()?;

    println!("Checking latest release for {asset}...");
    let sums_text = client
        .get(format!("{base_url}/SHA256SUMS"))
        .send()
        .await
        .context("Failed to fetch SHA256SUMS")?
        .error_for_status()
        .context("GitHub release SHA256SUMS not available yet")?
        .text()
        .await?;

    let expected_hash = sums_text
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let name = parts.next()?.trim_start_matches('*');
            if name == asset {
                Some(hash.to_lowercase())
            } else {
                None
            }
        })
        .ok_or_else(|| anyhow!("SHA256SUMS does not contain an entry for {asset}"))?;

    println!("Downloading {asset}...");
    let bytes = client
        .get(format!("{base_url}/{asset}"))
        .send()
        .await
        .context("Failed to download binary")?
        .error_for_status()
        .context("Release binary not found")?
        .bytes()
        .await?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let actual_hash: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();

    if actual_hash != expected_hash {
        return Err(anyhow!(
            "SHA-256 checksum mismatch!\n  expected: {expected_hash}\n  actual:   {actual_hash}"
        ));
    }

    let current_exe = std::env::current_exe().context("Cannot locate current executable")?;
    let tmp_path = current_exe.with_extension("update.tmp");
    fs::write(&tmp_path, &bytes).context("Failed to write temporary update binary")?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755))?;
    }

    fs::rename(&tmp_path, &current_exe)
        .context("Failed to replace current binary (check file permissions)")?;

    println!(
        "Verified SHA-256 and updated {} successfully!",
        current_exe.display()
    );
    Ok(())
}
