use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Serialize)]
struct UpdateManifest {
    update: UpdateInfo,
    files: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct UpdateInfo {
    format: u32,
    version: String,
    arch: String,
    release: u64,
}

fn usage() -> ! {
    eprintln!(
        "usage:\n\
         update-tool keygen <private.hex> <public.hex>\n\
         update-tool sign <bundle-dir> <private.hex>\n\
         update-tool verify <bundle-dir> <public.hex>"
    );
    std::process::exit(2);
}

fn read_hex_file(path: &Path, expected: usize) -> Result<Vec<u8>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?
        .trim()
        .to_string();
    let bytes = hex::decode(text)
        .map_err(|error| format!("invalid hex in {}: {error}", path.display()))?;
    if bytes.len() != expected {
        return Err(format!(
            "{} must contain {} bytes, got {}",
            path.display(),
            expected,
            bytes.len()
        ));
    }
    Ok(bytes)
}

fn keygen(private_path: &Path, public_path: &Path) -> Result<(), String> {
    use rand_core::OsRng;

    let signing_key = SigningKey::generate(&mut OsRng);
    let verifying_key = signing_key.verifying_key();
    fs::write(private_path, hex::encode(signing_key.to_bytes()) + "\n")
        .map_err(|error| format!("cannot write {}: {error}", private_path.display()))?;
    fs::write(public_path, hex::encode(verifying_key.to_bytes()) + "\n")
        .map_err(|error| format!("cannot write {}: {error}", public_path.display()))?;
    println!("Created private key {}", private_path.display());
    println!("Created public key {}", public_path.display());
    Ok(())
}

fn sha256(path: &Path) -> Result<String, String> {
    let data = fs::read(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(hex::encode(Sha256::digest(data)))
}

fn load_manifest(bundle: &Path) -> Result<(UpdateManifest, Vec<u8>), String> {
    let manifest_path = bundle.join("update.toml");
    let text = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("cannot read {}: {error}", manifest_path.display()))?;
    let manifest: UpdateManifest = toml::from_str(&text)
        .map_err(|error| format!("invalid {}: {error}", manifest_path.display()))?;

    if manifest.update.format != 1 {
        return Err(format!(
            "unsupported update format {}",
            manifest.update.format
        ));
    }
    if manifest.update.arch != "x86_64" && manifest.update.arch != "aarch64" {
        return Err(format!(
            "unsupported update architecture {}",
            manifest.update.arch
        ));
    }
    if manifest.update.version.trim().is_empty() {
        return Err("update version cannot be empty".to_string());
    }
    if manifest.files.is_empty() {
        return Err("update manifest has no files".to_string());
    }

    Ok((manifest, text.into_bytes()))
}

fn sign(bundle: &Path, private_path: &Path) -> Result<(), String> {
    let (_manifest, manifest_bytes) = load_manifest(bundle)?;
    let private_bytes = read_hex_file(private_path, 32)?;
    let mut private_array = [0_u8; 32];
    private_array.copy_from_slice(&private_bytes);
    let signing_key = SigningKey::from_bytes(&private_array);
    let signature = signing_key.sign(&manifest_bytes);
    fs::write(bundle.join("update.sig"), signature.to_bytes())
        .map_err(|error| format!("cannot write update.sig: {error}"))?;
    println!("Signed {} update in {}", _manifest.update.arch, bundle.display());
    Ok(())
}

fn verify(bundle: &Path, public_path: &Path) -> Result<(), String> {
    let (manifest, manifest_bytes) = load_manifest(bundle)?;
    let public_bytes = read_hex_file(public_path, 32)?;
    let mut public_array = [0_u8; 32];
    public_array.copy_from_slice(&public_bytes);
    let verifying_key = VerifyingKey::from_bytes(&public_array)
        .map_err(|error| format!("invalid public key: {error}"))?;

    let signature_bytes =
        fs::read(bundle.join("update.sig"))
            .map_err(|error| format!("cannot read update.sig: {error}"))?;
    if signature_bytes.len() != 64 {
        return Err(format!(
            "update.sig must contain 64 bytes, got {}",
            signature_bytes.len()
        ));
    }
    let signature = ed25519_dalek::Signature::from_bytes(
        &signature_bytes
            .as_slice()
            .try_into()
            .map_err(|_| "invalid signature length")?,
    );
    verifying_key
        .verify_strict(&manifest_bytes, &signature)
        .map_err(|error| format!("invalid update signature: {error}"))?;

    for (name, expected) in &manifest.files {
        let file_path = bundle.join(name);
        if file_path.is_dir() {
            return Err(format!("update file is a directory: {}", name));
        }
        let actual = sha256(&file_path)?;
        if actual != expected.to_ascii_lowercase() {
            return Err(format!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                name,
                expected,
                actual
            ));
        }
    }

    println!(
        "Verified update {} r{} for {}",
        manifest.update.version,
        manifest.update.release,
        manifest.update.arch
    );
    Ok(())
}

fn main() {
    let mut args = env::args().skip(1);
    let command = args.next();
    let first = args.next().map(PathBuf::from);
    let second = args.next().map(PathBuf::from);
    let extra = args.next();
    if extra.is_some() {
        usage();
    }

    let result = match (command.as_deref(), first, second) {
        (Some("keygen"), Some(private), Some(public)) => keygen(&private, &public),
        (Some("sign"), Some(bundle), Some(private)) => sign(&bundle, &private),
        (Some("verify"), Some(bundle), Some(public)) => verify(&bundle, &public),
        _ => usage(),
    };
    if let Err(error) = result {
        eprintln!("update-tool: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_stable() {
        let path = Path::new("/tmp/hasardos-update-test.bin");
        fs::write(path, b"hasardos").unwrap();
        assert_eq!(
            sha256(path).unwrap(),
            "2f67872d16d842bd83083a9002b8bfbcbca374a4025c980dc6f58737239a16b3"
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn signed_bundle_verifies_then_rejects_tampering() {
        let root = Path::new("/tmp/hasardos-update-sign-test");
        let _ = fs::remove_dir_all(root);
        fs::create_dir_all(root).unwrap();

        fs::write(root.join("payload.bin"), b"hasardos update").unwrap();
        fs::write(
            root.join("update.toml"),
            r#"format = 1

[update]
format = 1
version = "0.6.0"
arch = "x86_64"
release = 1

[files]
"payload.bin" = "c8d6e3e4a4f3..."
"#,
        )
        .unwrap();

        let private = root.join("private.hex");
        let public = root.join("public.hex");
        keygen(&private, &public).unwrap();
        fs::write(
            root.join("update.toml"),
            format!(
                r#"[update]
format = 1
version = "0.6.0"
arch = "x86_64"
release = 1

[files]
"payload.bin" = "{}"
"#,
                sha256(&root.join("payload.bin")).unwrap()
            ),
        )
        .unwrap();

        sign(root, &private).unwrap();
        verify(root, &public).unwrap();

        fs::write(root.join("payload.bin"), b"tampered").unwrap();
        assert!(verify(root, &public).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
