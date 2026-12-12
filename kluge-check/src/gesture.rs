use crate::{chunk_digest, CacheClient, ObjectClient, Placement};
use std::path::Path;

pub fn gesture(
    bytes: &[u8],
    mount_path: &str,
    kind: Placement,
    root: &str,
    cache: &CacheClient,
    objects: &ObjectClient,
) -> Result<(), String> {
    if !under(mount_path, root) {
        return Err("outside the team root".to_string());
    }
    match kind {
        Placement::Cache => {
            let digest = chunk_digest(bytes);
            cache.put_chunk(&digest, bytes)?;
            cache.put_file(mount_path, &digest, bytes.len() as u64, "644")?;
        }
        Placement::Object => objects.put_object(mount_path, bytes)?,
        Placement::Omitted => return Err("omitted from the laptop".to_string()),
    }
    Ok(())
}

pub fn gesture_out(key: &str, local: &Path, objects: &ObjectClient) -> Result<(), String> {
    let bytes = objects.get_object(key)?;
    if let Some(parent) = local.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    std::fs::write(local, bytes).map_err(|err| err.to_string())
}

fn under(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    path == root || path.starts_with(&format!("{root}/"))
}
