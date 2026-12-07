//! Private `0700`/`0600` runtime directory resolution and MCP path confinement.

use std::path::{Component, Path, PathBuf};

use crate::error::{CoreError, CoreResult};

pub const RUNTIME_DIR_ENV: &str = "AGENT_GALAXY_RUNTIME_DIR";

/// Resolve the private `0700` runtime directory (`AGENT_GALAXY_RUNTIME_DIR`,
/// `$XDG_RUNTIME_DIR/agent-galaxy`, or `~/.cache/agent-galaxy`).
pub fn resolve_runtime_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    if let Ok(custom) = std::env::var(RUNTIME_DIR_ENV) {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom.trim());
        }
    }
    #[cfg(unix)]
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_dir() {
            return PathBuf::from(trimmed).join("agent-galaxy");
        }
    }
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("agent-galaxy")
}

/// Ensure `dir` exists as a non-symlink `0700` directory.
pub fn ensure_private_dir(dir: &Path) -> CoreResult<PathBuf> {
    if let Ok(meta) = std::fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::coded(
                "UNSAFE_RUNTIME_DIR",
                format!("Refusing symlink runtime directory: {}", dir.display()),
            ));
        }
    }
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir.to_path_buf())
}

/// Atomically write bytes to a `0600` file (rejecting symlinks).
pub fn write_private_bytes(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::coded(
                "UNSAFE_OUTPUT_PATH",
                format!("Refusing to overwrite symlink: {}", path.display()),
            ));
        }
    }
    let tmp = path.with_extension("tmp.priv");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Confine an MCP-supplied output path strictly inside `allowed_dir` with required suffix,
/// rejecting `..` traversal, absolute escapes, and symlinks.
pub fn validate_mcp_output_path(
    raw: &str,
    allowed_dir: &Path,
    required_suffix: &str,
) -> CoreResult<PathBuf> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.contains('\0') {
        return Err(CoreError::coded(
            "UNSAFE_OUTPUT_PATH",
            "Output path cannot be empty.",
        ));
    }
    let base = ensure_private_dir(allowed_dir)?;
    let canon_base = std::fs::canonicalize(&base).unwrap_or(base);
    let candidate_rel = Path::new(cleaned);
    for comp in candidate_rel.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(CoreError::coded(
                "UNSAFE_OUTPUT_PATH",
                format!("Path traversal '..' is not permitted in MCP output_path: {raw:?}"),
            ));
        }
    }
    let joined = if candidate_rel.is_absolute() {
        candidate_rel.to_path_buf()
    } else {
        canon_base.join(candidate_rel)
    };
    let name = joined.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !name
        .to_ascii_lowercase()
        .ends_with(&required_suffix.to_ascii_lowercase())
    {
        return Err(CoreError::coded(
            "UNSAFE_OUTPUT_PATH",
            format!("MCP output path must end with '{required_suffix}': {raw:?}"),
        ));
    }
    let parent = joined.parent().ok_or_else(|| {
        CoreError::coded(
            "UNSAFE_OUTPUT_PATH",
            format!("Invalid output path: {raw:?}"),
        )
    })?;
    if parent.exists() {
        let canon_parent = std::fs::canonicalize(parent)?;
        if !canon_parent.starts_with(&canon_base) {
            return Err(CoreError::coded(
                "UNSAFE_OUTPUT_PATH",
                format!(
                    "MCP output path escapes private runtime dir {}: {raw:?}",
                    canon_base.display()
                ),
            ));
        }
    } else if !joined.starts_with(&canon_base) {
        return Err(CoreError::coded(
            "UNSAFE_OUTPUT_PATH",
            format!(
                "MCP output path escapes private runtime dir {}: {raw:?}",
                canon_base.display()
            ),
        ));
    }
    if let Ok(meta) = std::fs::symlink_metadata(&joined) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::coded(
                "UNSAFE_OUTPUT_PATH",
                format!("Refusing symlink output path: {raw:?}"),
            ));
        }
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_output_path_confines_to_runtime_dir_and_blocks_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let ok = validate_mcp_output_path("shot.png", tmp.path(), ".png").unwrap();
        assert!(ok.ends_with("shot.png"));
        assert!(validate_mcp_output_path("../escape.png", tmp.path(), ".png").is_err());
        assert!(validate_mcp_output_path("/etc/passwd.png", tmp.path(), ".png").is_err());
        assert!(validate_mcp_output_path("shot.jpg", tmp.path(), ".png").is_err());
    }
}
