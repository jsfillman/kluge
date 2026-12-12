use crate::{chunk_digest, classify, CacheClient, ObjectClient, Placement, Spec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub path: String,
    pub size: u64,
    pub digest: String,
    pub placement: Placement,
}

pub fn publish(
    spec: &Spec,
    files: &[(&str, u64, Option<&[u8]>)],
    cache: &CacheClient,
    objects: &ObjectClient,
) -> Result<Vec<ManifestEntry>, String> {
    let facts: Vec<(&str, u64)> = files.iter().map(|(path, size, _)| (*path, *size)).collect();
    let classes = classify(spec, &facts, None);
    let mut manifest = Vec::new();
    for ((path, size, bytes), (_, placement)) in files.iter().zip(classes) {
        if placement == Placement::Omitted {
            continue;
        }
        let bytes = bytes.ok_or_else(|| format!("{path} was not read"))?;
        let digest = chunk_digest(bytes);
        match placement {
            Placement::Cache => {
                cache.put_chunk(&digest, bytes)?;
                cache.put_file(path, &digest, *size, "644")?;
            }
            Placement::Object => objects.put_object(path, bytes)?,
            Placement::Omitted => continue,
        }
        manifest.push(ManifestEntry {
            path: (*path).to_string(),
            size: *size,
            digest,
            placement,
        });
    }
    Ok(manifest)
}
