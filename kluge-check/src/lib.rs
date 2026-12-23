mod cache;
mod gesture;
mod objects;
mod publish;
mod queue;
pub use cache::{chunk_digest, decode_path, encode_path, file_digest, serve_chunks, CacheClient, FileMeta};
pub use gesture::{gesture, gesture_out};
pub use objects::{serve_objects, ObjectClient, ObjectMeta};
pub use publish::{publish, ManifestEntry};
pub use queue::{
    bounded_priority, format_load, load_page, load_report, place, review, review_with, Assignment, ClaimWork,
    Decision, Evidence, JobOrder, LoadJob, LoadReport, LoadSnapshot, PoolOffer, QueueConfig, QueuePlan,
    WaitLine, Window,
};

pub fn crate_name() -> &'static str {
    "kluge-check"
}

pub fn select_outputs(into: &str, files: &[String]) -> (Vec<String>, Vec<Diagnostic>) {
    let mut kept = Vec::new();
    let mut diagnostics = Vec::new();
    let prefix = format!("{}/", into.trim_end_matches('/'));
    for file in files {
        if file.split('/').any(|part| part == "..") {
            diagnostics.push(plain(Code::PathEscape, "output path leaves into", 1, file));
            continue;
        }
        if file == into || file.starts_with(&prefix) {
            kept.push(file.clone());
        }
    }
    (kept, diagnostics)
}

#[derive(Debug, Clone)]
pub struct AdmitView {
    pub allow: Vec<String>,
    pub require_digest: bool,
    pub pull_ok: bool,
    pub teams: Vec<String>,
    pub caller: Option<String>,
    pub max_wall_secs: u64,
}

pub fn check_admit(spec: &Spec, view: &AdmitView) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    if view.caller.is_none() {
        diagnostics.push(plain(
            Code::AuthIdentity,
            "caller is not authenticated",
            1,
            "team",
        ));
    }
    if let Some(team) = &spec.team {
        if !view.teams.is_empty() && !view.teams.iter().any(|allowed| allowed == team) {
            diagnostics.push(plain(
                Code::AuthTeam,
                "caller cannot charge this team",
                1,
                team,
            ));
        }
    }
    if let Some(name) = &spec.name {
        if !valid_name(name) {
            diagnostics.push(plain(
                Code::NameSyntax,
                "name does not match the pattern",
                1,
                name,
            ));
        }
    }
    if let Some(image) = &spec.image {
        let allowed = view.allow.iter().any(|prefix| image.starts_with(prefix));
        let pinned = image.contains('@') || (!image.ends_with(":latest") && image.contains(':'));
        if !allowed || (view.require_digest && !image.contains('@')) {
            diagnostics.push(Diagnostic {
                severity: Severity::Error,
                ..plain(Code::ImageDenied, "image is not allowed", 1, image)
            });
        } else if image.ends_with(":latest") {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                ..plain(Code::ImageDenied, "floating tag", 1, image)
            });
        }
        if !view.pull_ok {
            diagnostics.push(plain(
                Code::ImagePull,
                "the cluster cannot pull the image",
                1,
                image,
            ));
        }
        let _ = pinned;
    }
    if let Some(duration) = spec.duration {
        if duration.as_secs() > view.max_wall_secs {
            diagnostics.push(plain(
                Code::TimeCeiling,
                format!("for exceeds the ceiling of {} seconds", view.max_wall_secs),
                1,
                "for",
            ));
        }
    }
    diagnostics
}

/// A server's own refusal, as a diagnostic about one phrase.
pub fn refusal_of(code: Code, message: &str, text: &str) -> Diagnostic {
    plain(code, message, 1, text)
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && name.len() <= 63
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[derive(Debug, Clone)]
pub struct FsView {
    pub root: String,
    pub existing: Vec<String>,
    pub links: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Cache,
    Object,
    Omitted,
}

pub fn classify(
    spec: &Spec,
    files: &[(&str, u64)],
    spill: Option<u64>,
) -> Vec<(String, Placement)> {
    let spill = spill.unwrap_or(1024 * 1024 * 1024);
    files
        .iter()
        .map(|(path, size)| {
            let place = if spec
                .into
                .as_deref()
                .is_some_and(|into| path_under(path, into))
            {
                Placement::Object
            } else if *size > spill {
                Placement::Object
            } else if spec.dir.as_deref().is_some_and(|dir| path_under(path, dir)) {
                Placement::Cache
            } else {
                Placement::Omitted
            };
            ((*path).to_string(), place)
        })
        .collect()
}

fn path_under(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    path == root || path.starts_with(&format!("{root}/"))
}

pub fn inspect_root(
    root: &std::path::Path,
    dir: &std::path::Path,
    into: Option<&std::path::Path>,
) -> Vec<Diagnostic> {
    let mut diagnostics = inspect_one(root, dir, "dir");
    if let Some(into) = into {
        diagnostics.extend(inspect_one(root, into, "into"));
    }
    diagnostics
}

fn inspect_one(root: &std::path::Path, path: &std::path::Path, label: &str) -> Vec<Diagnostic> {
    let text = path.display().to_string();
    if !normalize_path(path).starts_with(&normalize_path(root)) {
        return vec![plain(
            Code::PathEscape,
            format!("{label} leaves the team root"),
            1,
            text,
        )];
    }
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(_) => {
            return vec![plain(
                Code::PathMissing,
                format!("{label} does not exist"),
                1,
                text,
            )]
        }
    };
    if let (Ok(real_root), Ok(real_path)) = (root.canonicalize(), path.canonicalize()) {
        if !real_path.starts_with(&real_root) {
            return vec![plain(
                Code::PathEscape,
                format!("{label} leaves the team root"),
                1,
                text,
            )];
        }
    }
    if !meta.is_dir() || std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o200 == 0 {
        return vec![plain(
            Code::PathMissing,
            format!("{label} is not writable"),
            1,
            text,
        )];
    }
    Vec::new()
}

fn normalize_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut stack = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                stack.pop();
            }
            std::path::Component::CurDir => {}
            other => stack.push(other.as_os_str()),
        }
    }
    stack
}

pub fn check_paths(spec: &Spec, fs: &FsView) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (label, value) in [("dir", spec.dir.as_deref()), ("into", spec.into.as_deref())] {
        let Some(value) = value else { continue };
        let resolved = resolve_fs_path(value, fs);
        if !within_root(&resolved, &fs.root) {
            diagnostics.push(plain(
                Code::PathEscape,
                format!("{label} leaves the team root"),
                1,
                value,
            ));
        } else if !fs.existing.iter().any(|path| path == &resolved) {
            diagnostics.push(plain(
                Code::PathMissing,
                format!("{label} does not exist"),
                1,
                value,
            ));
        }
    }
    diagnostics
}

fn resolve_fs_path(path: &str, fs: &FsView) -> String {
    let path = fs
        .links
        .iter()
        .find(|(from, _)| from == path)
        .map(|(_, target)| target.clone())
        .unwrap_or_else(|| path.to_string());
    let mut stack = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            stack.pop();
        } else {
            stack.push(part);
        }
    }
    format!("/{}", stack.join("/"))
}

fn within_root(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    path == root || path.starts_with(&format!("{root}/"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeFact {
    pub kind: String,
    pub gpus: u32,
    pub healthy: bool,
    pub free: bool,
}

pub fn nodes_from(node_list: &str, pod_list: &str) -> Result<Vec<NodeFact>, String> {
    let nodes: serde_json::Value =
        serde_json::from_str(node_list).map_err(|err| err.to_string())?;
    let pods: serde_json::Value = serde_json::from_str(pod_list).map_err(|err| err.to_string())?;
    let occupied = occupied_nodes(&pods);
    let mut facts = Vec::new();
    for node in nodes
        .get("items")
        .and_then(|item| item.as_array())
        .into_iter()
        .flatten()
    {
        if let Some(fact) = node_fact(node, &occupied) {
            facts.push(fact);
        }
    }
    Ok(facts)
}

fn occupied_nodes(pods: &serde_json::Value) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for pod in pods
        .get("items")
        .and_then(|item| item.as_array())
        .into_iter()
        .flatten()
    {
        let phase = pod
            .pointer("/status/phase")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if phase != "Pending" && phase != "Running" {
            continue;
        }
        let Some(node) = pod.pointer("/spec/nodeName").and_then(|item| item.as_str()) else {
            continue;
        };
        let requests = pod
            .pointer("/spec/containers")
            .and_then(|item| item.as_array())
            .into_iter()
            .flatten()
            .any(|container| {
                container
                    .pointer("/resources/requests")
                    .and_then(|item| item.get("nvidia.com/gpu"))
                    .and_then(|item| item.as_str())
                    .is_some_and(|count| count != "0")
            });
        if requests {
            names.insert(node.to_string());
        }
    }
    names
}

fn node_fact(
    node: &serde_json::Value,
    occupied: &std::collections::BTreeSet<String>,
) -> Option<NodeFact> {
    let taints = node
        .pointer("/spec/taints")
        .and_then(|item| item.as_array())?;
    let kluge = taints.iter().any(|taint| {
        taint.get("key").and_then(|item| item.as_str()) == Some("kluge.dev/pool")
            && taint.get("value").and_then(|item| item.as_str()) == Some("reserved")
            && taint.get("effect").and_then(|item| item.as_str()) == Some("NoSchedule")
    });
    if !kluge {
        return None;
    }
    let kind = node
        .pointer("/metadata/labels/kluge.dev~1gpu")
        .and_then(|item| item.as_str())
        .or_else(|| {
            node.pointer("/metadata/labels")
                .and_then(|item| item.get("kluge.dev/gpu"))
                .and_then(|item| item.as_str())
        })?
        .to_string();
    let gpus = node
        .pointer("/status/allocatable/nvidia.com~1gpu")
        .and_then(|item| item.as_str())
        .or_else(|| {
            node.pointer("/status/allocatable")
                .and_then(|item| item.get("nvidia.com/gpu"))
                .and_then(|item| item.as_str())
        })?
        .parse()
        .ok()?;
    if gpus == 0 || kind.is_empty() {
        return None;
    }
    let extra = taints.iter().any(|taint| {
        let field = |name: &str| taint.get(name).and_then(|item| item.as_str());
        let ours = field("key") == Some("kluge.dev/pool") && field("value") == Some("reserved");
        // A cloud's mark on a GPU node. Every run tolerates it.
        let gpu = field("key") == Some("nvidia.com/gpu");
        !((ours || gpu) && field("effect") == Some("NoSchedule"))
    });
    let cordoned = node
        .pointer("/spec/unschedulable")
        .and_then(|item| item.as_bool())
        .unwrap_or(false);
    let healthy = !extra && !cordoned;
    let name = node
        .pointer("/metadata/name")
        .and_then(|item| item.as_str())
        .unwrap_or("");
    let free = healthy && !occupied.contains(name);
    Some(NodeFact {
        kind,
        gpus,
        healthy,
        free,
    })
}

pub fn resolve_gpu_prefix(shape: &GpuShape, kinds: &[String]) -> Result<GpuShape, Diagnostic> {
    let mut matched = Vec::new();
    for kind in kinds {
        if kind.starts_with(&shape.kind) && !matched.iter().any(|item: &String| item == kind) {
            matched.push(kind.clone());
        }
    }
    match matched.len() {
        1 => Ok(GpuShape {
            count: shape.count,
            kind: matched[0].clone(),
        }),
        0 => Err(plain(
            Code::PoolType,
            "gpu type is not on the reserved pool",
            1,
            &shape.kind,
        )),
        _ => Err(plain(
            Code::ParseAmbiguous,
            matched.join(" "),
            1,
            &shape.kind,
        )),
    }
}

pub fn check_pool(spec: &Spec, nodes: &[NodeFact], quota: u32) -> Vec<Diagnostic> {
    let Some(requested) = spec.on.as_ref() else {
        return vec![plain(Code::PoolShape, "on is missing", 1, "on")];
    };
    let mut kinds = Vec::new();
    for node in nodes {
        if !kinds.contains(&node.kind) {
            kinds.push(node.kind.clone());
        }
    }
    let resolved = match resolve_gpu_prefix(requested, &kinds) {
        Ok(shape) => shape,
        Err(diagnostic) => return vec![diagnostic],
    };
    let shape = &resolved;
    let matching: Vec<&NodeFact> = nodes
        .iter()
        .filter(|node| node.kind == shape.kind)
        .collect();
    if matching.is_empty() {
        return vec![plain(
            Code::PoolType,
            "gpu type is not on the reserved pool",
            1,
            &shape.kind,
        )];
    }
    let per_node = matching[0].gpus;
    let healthy: Vec<&NodeFact> = matching
        .iter()
        .copied()
        .filter(|node| node.healthy)
        .collect();
    let healthy_count = healthy.len() as u32;
    if shape.count > per_node {
        if per_node == 0 || shape.count % per_node != 0 {
            return vec![plain(
                Code::PoolShape,
                "no machine has this shape",
                1,
                &format!("on {} {}", shape.count, shape.kind),
            )];
        }
        let wanted = shape.count / per_node;
        let total_gpus = per_node * healthy_count;
        let quota_machines = if per_node == 0 { 0 } else { quota / per_node };
        let legal = healthy_count.min(quota_machines);
        if wanted <= legal {
            return vec![suggestion_diag(
                Code::PoolShape,
                format!("each reserved node has {per_node} {}", shape.kind),
                1,
                &format!("on {} {}", shape.count, shape.kind),
                None,
                Suggestion {
                    auto: true,
                    replacement: format!("on {per_node} {}\nacross {wanted}", shape.kind),
                    command: String::new(),
                },
            )];
        }
        return vec![suggestion_diag(
            Code::PoolCapacity,
            "shape is larger than the pool",
            1,
            &format!("on {} {}", shape.count, shape.kind),
            None,
            Suggestion {
                auto: false,
                replacement: format!("on {per_node} {}\nacross {legal}", shape.kind),
                command: String::new(),
            },
        )];
    }
    let requested = spec.across;
    let total_requested = requested * shape.count;
    if requested > healthy_count || total_requested > quota {
        let legal = healthy_count.min(if shape.count == 0 {
            0
        } else {
            quota / shape.count
        });
        return vec![suggestion_diag(
            Code::PoolCapacity,
            "shape is larger than the pool",
            1,
            &format!("across {requested}"),
            None,
            Suggestion {
                auto: false,
                replacement: format!("on {} {}\nacross {legal}", shape.count, shape.kind),
                command: String::new(),
            },
        )];
    }
    let free = healthy.iter().filter(|node| node.free).count() as u32;
    if requested > free {
        return vec![Diagnostic {
            code: Code::PoolWaiting,
            severity: Severity::Note,
            message: format!("{free} of {healthy_count} machines are free"),
            span: Span {
                file: String::new(),
                line: 1,
                column: 1,
                text: format!("across {requested}"),
                label: None,
            },
            notes: Vec::new(),
            suggestions: Vec::new(),
        }];
    }
    Vec::new()
}

/// An API address as the host to connect to and the header that says who
/// is calling. The address is `HOST` or `TOKEN@HOST`.
pub fn endpoint(base: &str) -> (&str, String) {
    let base = base.trim_start_matches("http://");
    match base.split_once('@') {
        Some((token, host)) => (host, format!("Authorization: Bearer {token}\r\n")),
        None => (base, String::new()),
    }
}

pub fn pending_reason(workload: &str, pods: &str) -> Option<String> {
    let workload: serde_json::Value = serde_json::from_str(workload).ok()?;
    let pods: serde_json::Value =
        serde_json::from_str(pods).unwrap_or_else(|_| serde_json::json!({"items": []}));
    let conditions = workload
        .pointer("/status/conditions")
        .and_then(|value| value.as_array());
    let admitted = conditions.into_iter().flatten().any(|condition| {
        condition.get("type").and_then(|item| item.as_str()) == Some("Admitted")
            && condition.get("status").and_then(|item| item.as_str()) == Some("True")
    });
    if !admitted {
        for condition in conditions.into_iter().flatten() {
            let message = condition
                .get("message")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let reason = condition
                .get("reason")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            if message.to_ascii_lowercase().contains("quota") {
                return Some(message.to_string());
            }
            if reason == "PodsReady" || message.contains("not all runnable") {
                return Some(message.to_string());
            }
        }
    }
    if let Some(reason) = waiting_pull(&pods) {
        return Some(format!("image pull: {reason}"));
    }
    if admitted && unschedulable(&pods) {
        return Some("the pool is full".to_string());
    }
    None
}

pub fn explain_line(existing: &str, workload: &str, pods: &str) -> String {
    if !existing.is_empty() {
        return existing.to_string();
    }
    pending_reason(workload, pods).unwrap_or_default()
}

fn waiting_pull(pods: &serde_json::Value) -> Option<String> {
    for pod in pods
        .get("items")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        if pod.pointer("/status/phase").and_then(|item| item.as_str()) != Some("Pending") {
            continue;
        }
        for status in pod
            .pointer("/status/containerStatuses")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
        {
            let reason = status
                .pointer("/state/waiting/reason")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            if reason == "ImagePullBackOff" || reason == "ErrImagePull" {
                return Some(reason.to_string());
            }
        }
    }
    None
}

fn unschedulable(pods: &serde_json::Value) -> bool {
    pods.get("items")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .any(|pod| {
            pod.pointer("/status/phase").and_then(|item| item.as_str()) == Some("Pending")
                && pod
                    .pointer("/status/conditions")
                    .and_then(|value| value.as_array())
                    .into_iter()
                    .flatten()
                    .any(|condition| {
                        condition.get("reason").and_then(|item| item.as_str())
                            == Some("Unschedulable")
                    })
        })
}

pub fn render_workload(spec: &Spec) -> String {
    render_assigned(spec, "kluge", 0)
}

/// The Unix side of a run's owner. See docs/spec/identity.md "Files".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub user: String,
    pub uid: u32,
    /// The group new files get: the owner's own, or the run's.
    pub gid: u32,
    pub groups: Vec<u32>,
    pub home: Option<String>,
    /// The run names groups that can read it.
    pub shared: bool,
}

#[derive(Clone, Debug)]
pub struct Site {
    pub root: Option<String>,
    pub claim: String,
    pub memory: String,
    /// Who the pod runs as. None is whoever the image says.
    pub person: Option<Person>,
}

impl Default for Site {
    fn default() -> Self {
        Site {
            root: None,
            claim: "team".to_string(),
            memory: "16Gi".to_string(),
            person: None,
        }
    }
}

pub fn render_assigned(spec: &Spec, queue: &str, priority: i64) -> String {
    render_at(spec, queue, priority, &Site::default())
}

pub fn render_at(spec: &Spec, queue: &str, priority: i64, site: &Site) -> String {
    render_run(spec, 0, queue, priority, site)
}

/// What a run's objects are called: the name, cut so that the pod names
/// fit in 63 characters, and the number. A run with no number, which is 0,
/// is called by its name.
pub fn object_name(name: &str, number: u64) -> String {
    if number == 0 {
        return name.to_string();
    }
    format!("{}-{number}", name.get(..40).unwrap_or(name))
}

/// What a run is called to a person: `train #42`.
pub fn run_label(name: &str, number: u64) -> String {
    if number == 0 {
        return name.to_string();
    }
    format!("{name} #{number}")
}

/// A run's names inside its pods.
struct Called<'a> {
    name: &'a str,
    object: String,
    id: String,
}

pub fn render_run(spec: &Spec, number: u64, queue: &str, priority: i64, site: &Site) -> String {
    let name = spec.name.as_deref().unwrap_or("kluge");
    let object = object_name(name, number);
    let (id, labels) = if number == 0 {
        (name.to_string(), String::new())
    } else {
        (number.to_string(), format!("    kluge.dev/run: \"{number}\"\n    kluge.dev/name: {name}\n"))
    };
    let called = Called { name, object, id };
    let object = &called.object;
    let deadline = spec.duration.map(|d| d.as_secs()).unwrap_or(0);
    let pod = pod_template(spec, &called, if spec.across <= 1 { 6 } else { 12 }, site);
    let job = if spec.across <= 1 {
        format!(
            "apiVersion: batch/v1\nkind: Job\nmetadata:\n  name: {object}\n  labels:\n{labels}    kueue.x-k8s.io/queue-name: {queue}\n    kueue.x-k8s.io/priority: \"{priority}\"\nspec:\n  suspend: true\n  backoffLimit: 0\n  activeDeadlineSeconds: {deadline}\n  template:\n    spec:\n{pod}"
        )
    } else {
        format!(
            "apiVersion: jobset.x-k8s.io/v1alpha2\nkind: JobSet\nmetadata:\n  name: {object}\n  labels:\n{labels}    kueue.x-k8s.io/queue-name: {queue}\n    kueue.x-k8s.io/priority: \"{priority}\"\nspec:\n  replicatedJobs:\n  - name: workers\n    replicas: {}\n    template:\n      spec:\n        suspend: true\n        backoffLimit: 0\n        parallelism: 1\n        completions: 1\n        activeDeadlineSeconds: {deadline}\n        template:\n          spec:\n{pod}",
            spec.across
        )
    };
    format!("{job}---\n{}", render_configmap(spec, object))
}

fn pod_template(spec: &Spec, called: &Called, indent: usize, site: &Site) -> String {
    let i = " ".repeat(indent);
    let i2 = " ".repeat(indent + 2);
    let i4 = " ".repeat(indent + 4);
    let i6 = " ".repeat(indent + 6);
    let image = spec.image.as_deref().unwrap_or("");
    let dir = spec.dir.as_deref().unwrap_or("");
    let gpus = spec.on.as_ref().map(|on| on.count).unwrap_or(0);
    let mut body = String::new();
    body.push_str(&format!("{i}restartPolicy: Never\n"));
    if let Some(person) = &site.person {
        body.push_str(&format!("{i}securityContext:\n"));
        body.push_str(&format!("{i2}runAsNonRoot: true\n"));
        body.push_str(&format!("{i2}runAsUser: {}\n", person.uid));
        body.push_str(&format!("{i2}runAsGroup: {}\n", person.gid));
        body.push_str(&format!("{i2}supplementalGroups: {:?}\n", person.groups));
        body.push_str(&format!("{i2}seccompProfile:\n{i4}type: RuntimeDefault\n"));
    }
    body.push_str(&format!("{i}containers:\n"));
    body.push_str(&format!("{i}- name: kluge\n"));
    body.push_str(&format!("{i2}image: {image}\n"));
    body.push_str(&format!("{i2}workingDir: {dir}\n"));
    if site.person.is_some() {
        body.push_str(&format!("{i2}securityContext:\n"));
        body.push_str(&format!("{i4}allowPrivilegeEscalation: false\n"));
        body.push_str(&format!("{i4}capabilities:\n{i6}drop: [\"ALL\"]\n"));
    }
    body.push_str(&format!("{i2}command:\n"));
    if let Some(person) = &site.person {
        let umask = if person.shared { "027" } else { "077" };
        body.push_str(&format!("{i2}- sh\n{i2}- -c\n"));
        body.push_str(&format!("{i2}- \"umask {umask}; exec \\\"$@\\\"\"\n{i2}- kluge\n"));
    }
    if script_launch(spec) {
        for arg in ["bash", "--noprofile", "--norc", "/kluge/launch"] {
            body.push_str(&format!("{i2}- {arg}\n"));
        }
    } else if spec.script.is_some() {
        for arg in ["bash", "--noprofile", "--norc", "/kluge/script"] {
            body.push_str(&format!("{i2}- {arg}\n"));
        }
    } else {
        for arg in &spec.run {
            let escaped = arg.replace('\\', "\\\\").replace('"', "\\\"");
            body.push_str(&format!("{i2}- \"{escaped}\"\n"));
        }
    }
    let memory = spec.memory.clone().unwrap_or_else(|| site.memory.clone());
    let shm = shm_size(&memory);
    body.push_str(&format!("{i2}env:\n"));
    for (key, value) in &spec.with {
        push_env(&mut body, &i2, &i4, key, value);
    }
    write_allocation_env(&mut body, &i2, &i4, spec, called, gpus);
    if let Some(person) = &site.person {
        let home = person.home.as_deref().unwrap_or("/tmp");
        let run_dir = format!("{home}/.kluge/{}", called.id);
        for (key, value) in
            [("HOME", home), ("USER", &person.user), ("LOGNAME", &person.user), ("KLUGE_RUN_DIR", &run_dir)]
        {
            if !spec.with.iter().any(|(set, _)| set == key) {
                push_env(&mut body, &i2, &i4, key, value);
            }
        }
    }
    if let Some(pattern) = output_pattern(spec) {
        let expanded = expand_file(&pattern, called, spec.across);
        let stderr = spec
            .stderr
            .as_deref()
            .map(|path| expand_file(path, called, spec.across))
            .unwrap_or_else(|| expanded.clone());
        push_env(&mut body, &i2, &i4, "KLUGE_STDOUT", &expanded);
        push_env(&mut body, &i2, &i4, "KLUGE_STDERR", &stderr);
    } else if let Some(stderr) = &spec.stderr {
        let expanded = expand_file(stderr, called, spec.across);
        push_env(&mut body, &i2, &i4, "KLUGE_STDERR", &expanded);
    }
    if let Some(sig) = &spec.signal {
        let deadline = spec.duration.map(|d| d.as_secs()).unwrap_or(0);
        let at = deadline.saturating_sub(spec.signal_lead);
        push_env(&mut body, &i2, &i4, "KLUGE_SIGNAL", sig);
        push_env(&mut body, &i2, &i4, "KLUGE_SIGNAL_AT", &at.to_string());
    }
    body.push_str(&format!("{i2}resources:\n"));
    body.push_str(&format!("{i4}requests:\n"));
    if let Some(cpu) = &spec.cpus {
        body.push_str(&format!("{i6}cpu: \"{cpu}\"\n"));
    }
    body.push_str(&format!("{i6}memory: {memory}\n"));
    body.push_str(&format!("{i6}nvidia.com/gpu: \"{gpus}\"\n"));
    if let Some(device) = &spec.rdma {
        body.push_str(&format!("{i6}{device}: \"1\"\n"));
    }
    body.push_str(&format!("{i4}limits:\n"));
    if let Some(cpu) = &spec.cpus {
        body.push_str(&format!("{i6}cpu: \"{cpu}\"\n"));
    }
    body.push_str(&format!("{i6}memory: {memory}\n"));
    body.push_str(&format!("{i6}nvidia.com/gpu: \"{gpus}\"\n"));
    if let Some(device) = &spec.rdma {
        body.push_str(&format!("{i6}{device}: \"1\"\n"));
    }
    body.push_str(&format!("{i2}volumeMounts:\n"));
    let root = site.root.as_deref().unwrap_or(dir);
    body.push_str(&format!("{i2}- name: team\n"));
    body.push_str(&format!("{i4}mountPath: {root}\n"));
    body.push_str(&format!("{i2}- name: dshm\n"));
    body.push_str(&format!("{i4}mountPath: /dev/shm\n"));
    for (path, key) in file_mounts(spec) {
        body.push_str(&format!("{i2}- name: kluge-files\n"));
        body.push_str(&format!("{i4}mountPath: {path}\n"));
        body.push_str(&format!("{i4}subPath: {key}\n"));
    }
    if let Some(on) = &spec.on {
        if !on.kind.is_empty() {
            body.push_str(&format!("{i}nodeSelector:\n"));
            body.push_str(&format!("{i2}kluge.dev/gpu: {}\n", on.kind));
        }
    }
    body.push_str(&format!("{i}tolerations:\n"));
    body.push_str(&format!("{i}- key: kluge.dev/pool\n"));
    body.push_str(&format!("{i2}operator: Equal\n"));
    body.push_str(&format!("{i2}value: reserved\n"));
    body.push_str(&format!("{i2}effect: NoSchedule\n"));
    body.push_str(&format!("{i}- key: nvidia.com/gpu\n"));
    body.push_str(&format!("{i2}operator: Exists\n"));
    body.push_str(&format!("{i2}effect: NoSchedule\n"));
    body.push_str(&format!("{i}volumes:\n"));
    body.push_str(&format!("{i}- name: team\n"));
    body.push_str(&format!("{i2}persistentVolumeClaim:\n"));
    body.push_str(&format!("{i4}claimName: {}\n", site.claim));
    body.push_str(&format!("{i}- name: dshm\n"));
    body.push_str(&format!("{i2}emptyDir:\n"));
    body.push_str(&format!("{i4}medium: Memory\n"));
    body.push_str(&format!("{i4}sizeLimit: {shm}\n"));
    body.push_str(&format!("{i}- name: kluge-files\n"));
    body.push_str(&format!("{i2}configMap:\n"));
    body.push_str(&format!("{i4}name: {}-kluge\n", called.object));
    // Octal 0555. A ConfigMap file is not executable by default.
    body.push_str(&format!("{i4}defaultMode: 365\n"));
    body
}

fn output_pattern(spec: &Spec) -> Option<String> {
    if let Some(path) = &spec.stdout {
        return Some(path.clone());
    }
    spec.into.as_ref().map(|dir| format!("{dir}/%x-%j.out"))
}

fn script_launch(spec: &Spec) -> bool {
    spec.script.is_some()
        && (spec.across > 1 || output_pattern(spec).is_some() || spec.signal.is_some())
}

fn file_mounts(spec: &Spec) -> Vec<(&'static str, &'static str)> {
    let mut mounts = vec![("/kluge/hosts", "hosts")];
    if spec.script.is_some() {
        mounts.push(("/kluge/script", "script"));
    }
    if script_launch(spec) {
        mounts.push(("/kluge/launch", "launch"));
        mounts.push(("/kluge/wait", "wait"));
        mounts.push(("/kluge/srun", "srun"));
    }
    mounts
}

fn render_configmap(spec: &Spec, name: &str) -> String {
    let mut data = String::new();
    data.push_str("  hosts: ");
    data.push_str(&block_scalar(&hosts_text(name, spec.across)));
    if let Some(script) = &spec.script {
        data.push_str("  script: ");
        data.push_str(&block_scalar(script));
    }
    if script_launch(spec) {
        data.push_str("  launch: ");
        data.push_str(&block_scalar(LAUNCH));
        data.push_str("  wait: ");
        data.push_str(&block_scalar(WAIT));
        data.push_str("  srun: ");
        data.push_str(&block_scalar(SRUN));
    }
    format!("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: {name}-kluge\ndata:\n{data}")
}

fn hosts_text(name: &str, across: u32) -> String {
    (0..across.max(1))
        .map(|index| host_name(name, across, index))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A name a pod of the run can resolve: JobSet's pod name under its
/// headless service, or localhost when there is one pod.
fn host_name(name: &str, across: u32, index: u32) -> String {
    if across > 1 {
        format!("{name}-workers-{index}-0.{name}")
    } else {
        "localhost".to_string()
    }
}

const LAUNCH: &str = r#"#!/usr/bin/env bash
export PATH="/kluge:${PATH}"
if [ -n "${KLUGE_STDOUT}" ]; then
  mkdir -p "$(dirname "${KLUGE_STDOUT}")"
  exec >>"${KLUGE_STDOUT}" 2>>"${KLUGE_STDERR:-${KLUGE_STDOUT}}"
fi
if [ "${RANK}" != "0" ]; then
  exec /kluge/wait
fi
bash --noprofile --norc /kluge/script &
child=$!
if [ -n "${KLUGE_SIGNAL}" ]; then
  (
    sleep "${KLUGE_SIGNAL_AT}"
    kill -s "${KLUGE_SIGNAL}" "${child}"
  ) &
fi
wait "${child}"
"#;

const SRUN: &str = r#"#!/usr/bin/env bash
dir="${KLUGE_RUN_DIR:-${SLURM_SUBMIT_DIR}/.kluge/${SLURM_JOB_ID}}"
mkdirs() { [ -z "$1" ] || [ -d "$1" ] || { mkdirs "${1%/*}" && mkdir "$1"; }; }
mkdirs "${dir}"
printf '%q ' "$@" > "${dir}/srun.tmp"
mv "${dir}/srun.tmp" "${dir}/srun"
"$@"
"#;

const WAIT: &str = r#"#!/usr/bin/env bash
dir="${KLUGE_RUN_DIR:-${SLURM_SUBMIT_DIR}/.kluge/${SLURM_JOB_ID}}"
while [ ! -s "${dir}/srun" ]; do
  sleep 1
done
line=$(cat "${dir}/srun")
eval "exec ${line}"
"#;

fn block_scalar(body: &str) -> String {
    let mut out = String::from("|\n");
    for line in body.split('\n') {
        out.push_str("    ");
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn push_env(body: &mut String, i2: &str, i4: &str, key: &str, value: &str) {
    body.push_str(&format!("{i2}- name: {key}\n"));
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    body.push_str(&format!("{i4}value: \"{escaped}\"\n"));
}

fn write_allocation_env(body: &mut String, i2: &str, i4: &str, spec: &Spec, called: &Called, gpus: u32) {
    let nodes = spec.across.to_string();
    let cpus = spec.cpus.clone().unwrap_or_else(|| "1".to_string());
    let submit = spec.dir.clone().unwrap_or_default();
    let index = if spec.across > 1 {
        None
    } else {
        Some("0".to_string())
    };
    let pairs = [
        ("SLURM_JOB_ID", Some(called.id.clone())),
        ("SLURM_JOB_NAME", Some(called.name.to_string())),
        ("SLURM_NNODES", Some(nodes.clone())),
        ("SLURM_JOB_NUM_NODES", Some(nodes.clone())),
        ("SLURM_NODEID", index.clone()),
        ("SLURM_PROCID", index.clone()),
        ("SLURM_LOCALID", index.clone()),
        ("SLURM_NTASKS", Some(nodes.clone())),
        ("SLURM_CPUS_PER_TASK", Some(cpus)),
        ("SLURM_GPUS_ON_NODE", Some(gpus.to_string())),
        ("SLURM_SUBMIT_DIR", Some(submit)),
        ("RANK", index.clone()),
        ("WORLD_SIZE", Some(nodes)),
        ("LOCAL_RANK", index),
        ("MASTER_ADDR", Some(host_name(&called.object, spec.across, 0))),
        ("MASTER_PORT", Some("29500".to_string())),
    ];
    for (key, value) in pairs {
        match value {
            Some(value) => push_env(body, i2, i4, key, &value),
            None => push_index(body, i2, i4, key),
        }
    }
}

fn push_index(body: &mut String, i2: &str, i4: &str, key: &str) {
    let i6 = format!("{i4}  ");
    let i8 = format!("{i6}  ");
    body.push_str(&format!("{i2}- name: {key}\n"));
    body.push_str(&format!("{i4}valueFrom:\n"));
    body.push_str(&format!("{i6}fieldRef:\n"));
    body.push_str(&format!(
        "{i8}fieldPath: metadata.labels['jobset.sigs.k8s.io/job-index']\n"
    ));
}

fn expand_file(pattern: &str, called: &Called, across: u32) -> String {
    let node = if across > 1 { "$(RANK)" } else { "0" };
    pattern
        .replace("%j", &called.id)
        .replace("%x", called.name)
        .replace("%n", node)
}

fn shm_size(memory: &str) -> String {
    let bytes = parse_memory_bytes(memory).unwrap_or(16 * 1024 * 1024 * 1024);
    let half = bytes / 2;
    let gi = 1024 * 1024 * 1024;
    if half % gi == 0 {
        format!("{}Gi", half / gi)
    } else {
        format!("{}Mi", half / (1024 * 1024))
    }
}

fn parse_memory_bytes(value: &str) -> Option<u64> {
    let value = value.trim();
    let split = value
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let (number, suffix) = value.split_at(split);
    let number: u64 = number.parse().ok()?;
    let mult = match suffix.to_ascii_lowercase().as_str() {
        "k" | "ki" | "kb" => 1024,
        "m" | "mi" | "mb" => 1024 * 1024,
        "g" | "gi" | "gb" => 1024 * 1024 * 1024,
        "t" | "ti" | "tb" => 1024 * 1024 * 1024 * 1024,
        _ => return None,
    };
    Some(number.saturating_mul(mult))
}

#[derive(Debug, Clone)]
pub struct PoolMachine {
    pub kind: String,
    pub gpus: u32,
    pub count: u32,
}

pub struct ApplyOutcome {
    pub diagnostics: Vec<Diagnostic>,
    pub submitted: bool,
}

pub fn suggestions_for(text: &str, pool: &[PoolMachine]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if trimmed == "#SBATCH --exclusive" {
            diagnostics.push(suggestion_diag(
                Code::ParseSbatch,
                "directive has no translation",
                line,
                trimmed,
                Some("reserved nodes are already exclusive".to_string()),
                Suggestion {
                    auto: true,
                    replacement: String::new(),
                    command: String::new(),
                },
            ));
            continue;
        }
        let Some((token, value)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        if trimmed.starts_with('#') {
            continue;
        }
        if matches!(match_phrase(token), Match::None) {
            if let Some(phrase) = closest_phrase(token) {
                diagnostics.push(suggestion_diag(
                    Code::ParseUnknown,
                    "unknown phrase",
                    line,
                    trimmed,
                    None,
                    Suggestion {
                        auto: true,
                        replacement: format!("{phrase} {value}"),
                        command: String::new(),
                    },
                ));
            } else if parse_across(value).is_ok() {
                diagnostics.push(suggestion_diag(
                    Code::ParseUnknown,
                    "unknown phrase",
                    line,
                    trimmed,
                    None,
                    Suggestion {
                        auto: true,
                        replacement: format!("across {value}"),
                        command: String::new(),
                    },
                ));
            }
        }
        if token == "on" || matches!(match_phrase(token), Match::One("on")) {
            if let Ok(shape) = parse_on(value) {
                if let Some(suggestion) = shape_suggestion(&shape, pool) {
                    diagnostics.push(suggestion_diag(
                        Code::PoolShape,
                        format!(
                            "each reserved node has {} {}",
                            pool_gpus(pool, &shape.kind),
                            shape.kind
                        ),
                        line,
                        trimmed,
                        None,
                        suggestion,
                    ));
                }
            }
        }
    }
    diagnostics
}

pub fn apply_auto(path: &std::path::Path, pool: &[PoolMachine]) -> ApplyOutcome {
    let original = std::fs::read_to_string(path).unwrap_or_default();
    let first = suggestions_for(&original, pool);
    let mut text = original;
    for diagnostic in &first {
        for suggestion in &diagnostic.suggestions {
            if !suggestion.auto {
                continue;
            }
            if suggestion.replacement.is_empty() {
                text = text
                    .lines()
                    .filter(|line| line.trim() != diagnostic.span.text.trim())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
            } else if let Some(start) = text.find(&diagnostic.span.text) {
                let end = start + diagnostic.span.text.len();
                text.replace_range(start..end, &suggestion.replacement);
            }
        }
    }
    let _ = std::fs::write(path, &text);
    ApplyOutcome {
        diagnostics: suggestions_for(&text, pool),
        submitted: false,
    }
}

fn closest_phrase(token: &str) -> Option<&'static str> {
    let mut best: Vec<&str> = Vec::new();
    let mut best_distance = usize::MAX;
    for phrase in PHRASES {
        let distance = edit_distance(token, phrase);
        if distance == 0 || distance > 1 {
            continue;
        }
        if distance < best_distance {
            best_distance = distance;
            best.clear();
            best.push(phrase);
        } else if distance == best_distance {
            best.push(phrase);
        }
    }
    if best.len() == 1 {
        Some(best[0])
    } else {
        None
    }
}

fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (i, left_char) in left.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, right_char) in right.iter().enumerate() {
            let cost = if left_char == right_char { 0 } else { 1 };
            current.push(
                (previous[j + 1] + 1)
                    .min(current[j] + 1)
                    .min(previous[j] + cost),
            );
        }
        previous = current;
    }
    previous[right.len()]
}

fn shape_suggestion(shape: &GpuShape, pool: &[PoolMachine]) -> Option<Suggestion> {
    let per_node = pool_gpus(pool, &shape.kind);
    if per_node == 0 || shape.count <= per_node || shape.count % per_node != 0 {
        return None;
    }
    let wanted = shape.count / per_node;
    let have = pool
        .iter()
        .filter(|machine| machine.kind == shape.kind)
        .map(|machine| machine.count)
        .sum::<u32>();
    if have == 0 {
        return None;
    }
    let (across, auto) = if wanted <= have {
        (wanted, true)
    } else {
        (have, false)
    };
    Some(Suggestion {
        auto,
        replacement: format!("on {per_node} {}\nacross {across}", shape.kind),
        command: String::new(),
    })
}

fn pool_gpus(pool: &[PoolMachine], kind: &str) -> u32 {
    pool.iter()
        .find(|machine| machine.kind == kind)
        .map(|machine| machine.gpus)
        .unwrap_or(0)
}

fn suggestion_diag(
    code: Code,
    message: impl Into<String>,
    line: usize,
    text: &str,
    note: Option<String>,
    suggestion: Suggestion,
) -> Diagnostic {
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.into(),
        span: Span {
            file: String::new(),
            line,
            column: 1,
            text: text.to_string(),
            label: None,
        },
        notes: note.into_iter().collect(),
        suggestions: vec![suggestion],
    }
}

pub fn check_local_layers(klugefile: &str, file: &str, cli: &str) -> Vec<Diagnostic> {
    let (mut diagnostics, spec) = check_layers(klugefile, file, cli);
    if let Some(spec) = spec {
        if spec.run.len() == 1
            && is_local_script(&spec.run[0])
            && !std::path::Path::new(&spec.run[0]).is_file()
        {
            diagnostics.push(plain(
                Code::ParseRun,
                "local script does not exist",
                1,
                spec.run[0].clone(),
            ));
        }
    }
    diagnostics
}

/// The local errors that need none of the researcher's files.
pub fn check_invariants(text: &str) -> Vec<Diagnostic> {
    check_layers("", "", text).0
}

/// The same invariants over a spec that arrived already resolved.
pub fn check_spec(spec: &Spec) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    if spec.run.is_empty() && spec.script.is_none() {
        diagnostics.push(plain(Code::ParseRun, "run is missing", 1, "run"));
    }
    if spec.duration.is_none() {
        diagnostics.push(plain(Code::ParseDuration, "for is missing", 1, "for"));
    }
    diagnostics
}

fn check_layers(klugefile: &str, file: &str, cli: &str) -> (Vec<Diagnostic>, Option<Spec>) {
    let mut diagnostics = Vec::new();
    let base = match lex_layer(klugefile, &mut diagnostics) {
        Some(phrases) => phrases,
        None => return (diagnostics, None),
    };
    let file_phrases = match lex_layer(file, &mut diagnostics) {
        Some(phrases) => phrases,
        None => return (diagnostics, None),
    };
    let cli_phrases = match lex_layer(cli, &mut diagnostics) {
        Some(phrases) => phrases,
        None => return (diagnostics, None),
    };
    if !diagnostics.is_empty() {
        return (diagnostics, None);
    }
    match resolve(&base, &file_phrases, &cli_phrases) {
        Err(ResolveError::MissingRun) => {
            diagnostics.push(plain(Code::ParseRun, "run is missing", 1, "run"))
        }
        Err(ResolveError::Value { phrase: "for" }) => {
            diagnostics.push(plain(Code::ParseDuration, "for did not parse", 1, "for"))
        }
        Err(ResolveError::Value { phrase }) => {
            diagnostics.push(plain(Code::ParseUnknown, "value is not valid", 1, phrase))
        }
        Ok(spec) => {
            diagnostics.extend(check_spec(&spec));
            return (diagnostics, Some(spec));
        }
    }
    (diagnostics, None)
}

pub fn check_local_sbatch(text: &str) -> Vec<Diagnostic> {
    match read_sbatch(text) {
        Err(error) => vec![plain(
            Code::ParseSbatch,
            error.message,
            error.line,
            error.text,
        )],
        Ok(spec) => {
            let mut diagnostics = Vec::new();
            if spec.duration.is_none() {
                diagnostics.push(plain(Code::ParseDuration, "for is missing", 1, "for"));
            }
            diagnostics
        }
    }
}

fn lex_layer(text: &str, diagnostics: &mut Vec<Diagnostic>) -> Option<Vec<Phrase>> {
    match lex(text) {
        Ok(phrases) => Some(phrases),
        Err(LexError::Unknown { line, token }) => {
            diagnostics.push(plain(Code::ParseUnknown, "unknown phrase", line, token));
            None
        }
        Err(LexError::Ambiguous { line, names }) => {
            diagnostics.push(plain(
                Code::ParseAmbiguous,
                format!("matches {}", names.join(", ")),
                line,
                names.join(" "),
            ));
            None
        }
        Err(LexError::Duplicate {
            phrase,
            first_line,
            second_line,
        }) => {
            diagnostics.push(plain(
                Code::ParseDuplicate,
                format!("{phrase} is set on lines {first_line} and {second_line}"),
                second_line,
                phrase,
            ));
            None
        }
        Err(LexError::OpenQuote { line }) => {
            diagnostics.push(plain(Code::ParseRun, "a quote is not closed", line, "run"));
            None
        }
        Err(LexError::Unclosed { line }) => {
            diagnostics.push(plain(
                Code::ParseRun,
                "run block is not closed",
                line,
                "\"\"\"",
            ));
            None
        }
    }
}

fn is_local_script(token: &str) -> bool {
    token.starts_with("./") || token.starts_with('/') || token.starts_with("../")
}

fn plain(
    code: Code,
    message: impl Into<String>,
    line: usize,
    text: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.into(),
        span: Span {
            file: String::new(),
            line,
            column: 1,
            text: text.into(),
            label: None,
        },
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Diagnostic {
    pub code: Code,
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub notes: Vec<String>,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Code {
    #[serde(rename = "parse.unknown")]
    ParseUnknown,
    #[serde(rename = "parse.ambiguous")]
    ParseAmbiguous,
    #[serde(rename = "parse.duplicate")]
    ParseDuplicate,
    #[serde(rename = "parse.run")]
    ParseRun,
    #[serde(rename = "parse.duration")]
    ParseDuration,
    #[serde(rename = "parse.sbatch")]
    ParseSbatch,
    #[serde(rename = "pool.shape")]
    PoolShape,
    #[serde(rename = "pool.capacity")]
    PoolCapacity,
    #[serde(rename = "time.ceiling")]
    TimeCeiling,
    #[serde(rename = "pool.type")]
    PoolType,
    #[serde(rename = "pool.waiting")]
    PoolWaiting,
    #[serde(rename = "name.syntax")]
    NameSyntax,
    #[serde(rename = "path.escape")]
    PathEscape,
    #[serde(rename = "path.missing")]
    PathMissing,
    #[serde(rename = "path.denied")]
    PathDenied,
    #[serde(rename = "image.denied")]
    ImageDenied,
    #[serde(rename = "image.pull")]
    ImagePull,
    #[serde(rename = "auth.team")]
    AuthTeam,
    #[serde(rename = "auth.group")]
    AuthGroup,
    #[serde(rename = "auth.identity")]
    AuthIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Span {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub text: String,
    #[serde(default, skip_serializing)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Suggestion {
    pub auto: bool,
    pub replacement: String,
    pub command: String,
}

pub fn render(diagnostic: &Diagnostic) -> String {
    let code = serde_json::to_value(diagnostic.code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    };
    let width = diagnostic.span.line.to_string().len().max(2);
    let gutter = " ".repeat(width);
    let mut out = String::new();
    out.push_str(&format!("{severity}[{code}]: {}\n", diagnostic.message));
    out.push_str(&format!(
        "  --> {}:{}\n",
        diagnostic.span.file, diagnostic.span.line
    ));
    out.push_str(&format!("{gutter} |\n"));
    out.push_str(&format!(
        "{:>width$} | {}\n",
        diagnostic.span.line,
        diagnostic.span.text,
        width = width
    ));
    let caret_at = diagnostic.span.column.saturating_sub(1);
    let caret_len = diagnostic.span.text.len().saturating_sub(caret_at).max(1);
    let mut caret = format!("{gutter} | {:>pad$}", "", pad = caret_at);
    caret.push_str(&"^".repeat(caret_len));
    if let Some(label) = &diagnostic.span.label {
        caret.push(' ');
        caret.push_str(label);
    }
    out.push_str(&caret);
    out.push('\n');
    for note in &diagnostic.notes {
        out.push_str(&format!("{gutter} |\n"));
        out.push_str(&format!("{gutter} = note: {note}\n"));
    }
    if let Some(suggestion) = diagnostic.suggestions.first() {
        out.push_str(&format!("{gutter} |\n"));
        let mut replacement = suggestion.replacement.split('\n');
        if let Some(first) = replacement.next() {
            out.push_str(&format!(
                "{:>width$} - {}\n",
                diagnostic.span.line,
                diagnostic.span.text,
                width = width
            ));
            out.push_str(&format!(
                "{:>width$} + {first}\n",
                diagnostic.span.line,
                width = width
            ));
            let mut line = diagnostic.span.line;
            for extra in replacement {
                line += 1;
                out.push_str(&format!("{:>width$} + {extra}\n", line, width = width));
            }
        }
        out.push_str(&format!("{gutter} |\n"));
        out.push_str(&format!("  kluge run --fix {}\n", diagnostic.span.file));
    }
    out
}

pub fn sample_pool_shape() -> Diagnostic {
    Diagnostic {
        code: Code::PoolShape,
        severity: Severity::Error,
        message: "each reserved node has 8 h100".to_string(),
        span: Span {
            file: "ablation.kluge".to_string(),
            line: 2,
            column: 4,
            text: "on 32 h100".to_string(),
            label: Some("no machine has this shape".to_string()),
        },
        notes: vec!["32 GPUs is 4 machines of 8".to_string()],
        suggestions: vec![Suggestion {
            auto: true,
            replacement: "on 8 h100\nacross 4".to_string(),
            command: "kluge run train.py on 8 h100 across 4".to_string(),
        }],
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SbatchError {
    pub line: usize,
    pub text: String,
    pub message: String,
}

pub fn read_sbatch(text: &str) -> Result<Spec, SbatchError> {
    let mut spec = Spec {
        run: Vec::new(),
        on: None,
        across: 1,
        duration: None,
        image: None,
        name: None,
        into: None,
        with: Vec::new(),
        team: None,
        dir: None,
        project: None,
        group: Vec::new(),
        cpus: None,
        memory: None,
        script: None,
        stdout: None,
        stderr: None,
        signal: None,
        signal_lead: 0,
        export_names: Vec::new(),
        rdma: None,
        overrides: Vec::new(),
    };
    let mut body = Vec::new();
    let mut in_body = false;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if !in_body {
            if trimmed.is_empty() || trimmed.starts_with("#!") {
                continue;
            }
            if let Some(directive) = trimmed.strip_prefix("#SBATCH") {
                apply_sbatch(&mut spec, line, directive.trim())?;
                continue;
            }
            if trimmed.starts_with('#') {
                continue;
            }
            in_body = true;
        }
        body.push(raw);
    }
    let script = body.join("\n");
    if !script.is_empty() {
        spec.script = Some(script);
        spec.run.clear();
    }
    Ok(spec)
}

fn apply_sbatch(spec: &mut Spec, line: usize, directive: &str) -> Result<(), SbatchError> {
    let reject = || SbatchError {
        line,
        text: format!("#SBATCH {directive}"),
        message: "directive has no translation".to_string(),
    };
    let (flag, value) = split_sbatch_flag(directive).ok_or_else(reject)?;
    match flag.as_str() {
        "--job-name" => spec.name = Some(value),
        "--nodes" => {
            spec.across = value.parse().map_err(|_| reject())?;
        }
        "--gpus" | "--gpus-per-node" => {
            spec.on = Some(parse_gpu_request(&value).map_err(|_| reject())?);
        }
        "--gres" => {
            let rest = value.strip_prefix("gpu:").ok_or_else(reject)?;
            spec.on = Some(parse_gpu_request(rest).map_err(|_| reject())?);
        }
        "--cpus-per-task" => spec.cpus = Some(value),
        "--mem" => spec.memory = Some(value),
        "--time" => spec.duration = Some(parse_slurm_time(&value).map_err(|_| reject())?),
        "--account" => spec.team = Some(value),
        "--output" => spec.stdout = Some(value),
        "--error" => spec.stderr = Some(value),
        "--chdir" => spec.dir = Some(value),
        "--signal" => {
            let (sig, lead) = parse_signal(&value).ok_or_else(reject)?;
            spec.signal = Some(sig);
            spec.signal_lead = lead;
        }
        "--export" => {
            if value.split(',').any(|name| name.trim() == "ALL") {
                return Err(SbatchError {
                    line,
                    text: format!("#SBATCH {directive}"),
                    message: "the container starts clean".to_string(),
                });
            }
            if value.trim() != "NONE" {
                spec.export_names = value
                    .split(',')
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty())
                    .collect();
            }
        }
        _ => return Err(reject()),
    }
    Ok(())
}

fn parse_signal(value: &str) -> Option<(String, u64)> {
    let rest = value.strip_prefix("B:")?;
    let (sig, seconds) = rest.split_once('@')?;
    if sig.is_empty() || !sig.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some((sig.to_string(), seconds.parse().ok()?))
}

fn split_sbatch_flag(directive: &str) -> Option<(String, String)> {
    let directive = directive.trim();
    if !directive.starts_with("--") {
        return None;
    }
    if let Some((flag, value)) = directive.split_once('=') {
        Some((flag.to_string(), value.trim().to_string()))
    } else if let Some((flag, value)) = directive.split_once(char::is_whitespace) {
        Some((flag.to_string(), value.trim().to_string()))
    } else {
        None
    }
}

fn parse_gpu_request(value: &str) -> Result<GpuShape, ()> {
    let parts: Vec<&str> = value.split(':').collect();
    match parts.as_slice() {
        [count] => Ok(GpuShape {
            count: count.parse().map_err(|_| ())?,
            kind: String::new(),
        }),
        [kind, count] => Ok(GpuShape {
            count: count.parse().map_err(|_| ())?,
            kind: (*kind).to_string(),
        }),
        _ => Err(()),
    }
}

fn parse_slurm_time(value: &str) -> Result<std::time::Duration, ()> {
    let (days, clock) = match value.split_once('-') {
        Some((days, clock)) => (days.parse::<u64>().map_err(|_| ())?, clock),
        None => (0, value),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    let seconds = match parts.as_slice() {
        [minutes] => minutes.parse::<u64>().map_err(|_| ())? * 60,
        [minutes, seconds] => {
            minutes.parse::<u64>().map_err(|_| ())? * 60 + seconds.parse::<u64>().map_err(|_| ())?
        }
        [hours, minutes, seconds] => {
            hours.parse::<u64>().map_err(|_| ())? * 3600
                + minutes.parse::<u64>().map_err(|_| ())? * 60
                + seconds.parse::<u64>().map_err(|_| ())?
        }
        _ => return Err(()),
    };
    Ok(std::time::Duration::from_secs(
        days * 24 * 60 * 60 + seconds,
    ))
}

pub fn render_sentence(spec: &Spec) -> String {
    let mut lines = Vec::new();
    if !spec.run.is_empty() {
        lines.push(format!("run {}", join_words(&spec.run)));
    }
    if let Some(on) = &spec.on {
        if on.count == 1 {
            lines.push(format!("on {}", on.kind));
        } else {
            lines.push(format!("on {} {}", on.count, on.kind));
        }
    }
    lines.push(format!("across {}", spec.across));
    if let Some(duration) = spec.duration {
        lines.push(format!("for {}", format_duration(duration)));
    }
    if let Some(image) = &spec.image {
        lines.push(format!("use {image}"));
    }
    if let Some(name) = &spec.name {
        lines.push(format!("name {name}"));
    }
    if let Some(into) = &spec.into {
        lines.push(format!("into {into}"));
    }
    for (key, value) in &spec.with {
        lines.push(format!("with {key}={value}"));
    }
    if let Some(team) = &spec.team {
        lines.push(format!("team {team}"));
    }
    if let Some(project) = &spec.project {
        lines.push(format!("project {project}"));
    }
    if !spec.group.is_empty() {
        lines.push(format!("group {}", spec.group.join(" ")));
    }
    if let Some(dir) = &spec.dir {
        lines.push(format!("dir {dir}"));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn format_duration(duration: std::time::Duration) -> String {
    let seconds = duration.as_secs();
    if seconds % 3600 == 0 {
        let hours = seconds / 3600;
        if hours == 1 {
            "1 hour".to_string()
        } else {
            format!("{hours} hours")
        }
    } else {
        let minutes = seconds / 60;
        if minutes == 1 {
            "1 minute".to_string()
        } else {
            format!("{minutes} minutes")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Layer {
    Klugefile,
    File,
    Cli,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideNote {
    pub phrase: &'static str,
    pub from: Layer,
    pub to: Layer,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spec {
    pub run: Vec<String>,
    pub on: Option<GpuShape>,
    pub across: u32,
    #[serde(default, with = "duration_secs")]
    pub duration: Option<std::time::Duration>,
    pub image: Option<String>,
    pub name: Option<String>,
    pub into: Option<String>,
    pub with: Vec<(String, String)>,
    pub team: Option<String>,
    pub dir: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    /// The groups that can read the run. None of them is a private run.
    #[serde(default)]
    pub group: Vec<String>,
    pub cpus: Option<String>,
    pub memory: Option<String>,
    pub script: Option<String>,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub signal: Option<String>,
    pub signal_lead: u64,
    pub export_names: Vec<String>,
    pub rdma: Option<String>,
    #[serde(skip)]
    pub overrides: Vec<OverrideNote>,
}

mod duration_secs {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::time::Duration;

    pub fn serialize<S: Serializer>(
        value: &Option<Duration>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(duration) => serializer.serialize_some(&duration.as_secs()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Duration>, D::Error> {
        Ok(Option::<u64>::deserialize(deserializer)?.map(Duration::from_secs))
    }
}

pub fn request_rdma(spec: &mut Spec, device: Option<&str>) {
    spec.rdma = match device {
        Some(device) if spec.across > 1 && !device.is_empty() => Some(device.to_string()),
        _ => None,
    };
}

pub fn fill_export(spec: &mut Spec, env: &[(&str, &str)]) {
    for name in &spec.export_names {
        if let Some((_, value)) = env.iter().find(|(key, _)| key == name) {
            spec.with.push((name.clone(), (*value).to_string()));
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError {
    MissingRun,
    Value { phrase: &'static str },
}

pub fn resolve(
    klugefile: &[Phrase],
    file: &[Phrase],
    cli: &[Phrase],
) -> Result<Spec, ResolveError> {
    let mut spec = Spec {
        run: Vec::new(),
        on: None,
        across: 1,
        duration: None,
        image: None,
        name: None,
        into: None,
        with: Vec::new(),
        team: None,
        dir: None,
        project: None,
        group: Vec::new(),
        cpus: None,
        memory: None,
        script: None,
        stdout: None,
        stderr: None,
        signal: None,
        signal_lead: 0,
        export_names: Vec::new(),
        rdma: None,
        overrides: Vec::new(),
    };
    let mut origin: Vec<(&'static str, Layer)> = Vec::new();
    apply(&mut spec, &mut origin, klugefile, Layer::Klugefile)?;
    apply(&mut spec, &mut origin, file, Layer::File)?;
    apply(&mut spec, &mut origin, cli, Layer::Cli)?;
    if spec.run.is_empty() && spec.script.is_none() {
        return Err(ResolveError::MissingRun);
    }
    Ok(spec)
}

/// The layers around a spec that is already read, such as an `#SBATCH` file:
/// the `Klugefile` under it, and the typed phrases over it. What the middle
/// spec sets wins over the `Klugefile`. A GPU request with no type keeps the
/// type the `Klugefile` names.
pub fn resolve_over(klugefile: &[Phrase], middle: Spec, cli: &[Phrase]) -> Result<Spec, ResolveError> {
    let mut origin: Vec<(&'static str, Layer)> = Vec::new();
    let mut spec = Spec {
        run: Vec::new(),
        script: None,
        ..middle.clone()
    };
    spec.on = None;
    spec.across = 1;
    spec.duration = None;
    spec.image = None;
    spec.name = None;
    spec.into = None;
    spec.with = Vec::new();
    spec.team = None;
    spec.dir = None;
    spec.project = None;
    spec.group = Vec::new();
    apply(&mut spec, &mut origin, klugefile, Layer::Klugefile)?;
    let mut take = |name: &'static str| {
        if let Some(slot) = origin.iter_mut().find(|(known, _)| *known == name) {
            slot.1 = Layer::File;
        } else {
            origin.push((name, Layer::File));
        }
    };
    if !middle.run.is_empty() || middle.script.is_some() {
        spec.run = middle.run;
        spec.script = middle.script;
        take("run");
    }
    if let Some(mut shape) = middle.on {
        if shape.kind.is_empty() {
            if let Some(under) = &spec.on {
                shape.kind = under.kind.clone();
            }
        }
        spec.on = Some(shape);
        take("on");
    }
    if middle.across != 1 {
        spec.across = middle.across;
        take("across");
    }
    if middle.duration.is_some() {
        spec.duration = middle.duration;
        take("for");
    }
    if middle.image.is_some() {
        spec.image = middle.image;
        take("use");
    }
    if middle.name.is_some() {
        spec.name = middle.name;
        take("name");
    }
    if middle.into.is_some() {
        spec.into = middle.into;
        take("into");
    }
    if !middle.with.is_empty() {
        spec.with = middle.with;
        take("with");
    }
    if middle.team.is_some() {
        spec.team = middle.team;
        take("team");
    }
    if middle.dir.is_some() {
        spec.dir = middle.dir;
        take("dir");
    }
    if middle.project.is_some() {
        spec.project = middle.project;
        take("project");
    }
    if !middle.group.is_empty() {
        spec.group = middle.group;
        take("group");
    }
    apply(&mut spec, &mut origin, cli, Layer::Cli)?;
    if spec.run.is_empty() && spec.script.is_none() {
        return Err(ResolveError::MissingRun);
    }
    Ok(spec)
}

fn apply(
    spec: &mut Spec,
    origin: &mut Vec<(&'static str, Layer)>,
    phrases: &[Phrase],
    layer: Layer,
) -> Result<(), ResolveError> {
    let mut with_from_this_layer = false;
    for phrase in phrases {
        if phrase.name == "with" && !with_from_this_layer {
            if origin
                .iter()
                .any(|(name, from)| *name == "with" && *from != layer)
            {
                spec.with.clear();
            }
            with_from_this_layer = true;
        }
        if let Some((_, from)) = origin.iter().find(|(name, _)| *name == phrase.name) {
            if *from != layer {
                spec.overrides.push(OverrideNote {
                    phrase: phrase.name,
                    from: *from,
                    to: layer,
                });
            }
        }
        if let Some(slot) = origin.iter_mut().find(|(name, _)| *name == phrase.name) {
            slot.1 = layer;
        } else {
            origin.push((phrase.name, layer));
        }
        set_phrase(spec, phrase)?;
    }
    Ok(())
}

fn set_phrase(spec: &mut Spec, phrase: &Phrase) -> Result<(), ResolveError> {
    let bad = || ResolveError::Value {
        phrase: phrase.name,
    };
    match phrase.name {
        "run" => {
            if phrase.script {
                spec.script = Some(phrase.value.clone());
                spec.run.clear();
            } else {
                spec.script = None;
                spec.run = split_words(&phrase.value).ok_or_else(bad)?;
            }
        }
        "on" => spec.on = Some(parse_on(&phrase.value).map_err(|_| bad())?),
        "across" => spec.across = parse_across(&phrase.value).map_err(|_| bad())?,
        "for" => spec.duration = Some(parse_for(&phrase.value).map_err(|_| bad())?),
        "use" => spec.image = Some(phrase.value.clone()),
        "name" => spec.name = Some(phrase.value.clone()),
        "into" => spec.into = Some(phrase.value.clone()),
        "with" => spec
            .with
            .push(parse_with(&phrase.value).map_err(|_| bad())?),
        "team" => spec.team = Some(phrase.value.clone()),
        "dir" => spec.dir = Some(phrase.value.clone()),
        "project" => spec.project = Some(phrase.value.clone()),
        "group" => spec.group = phrase.value.split_whitespace().map(str::to_string).collect(),
        _ => {}
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Phrase {
    pub line: usize,
    pub name: &'static str,
    pub value: String,
    pub script: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LexError {
    Unknown {
        line: usize,
        token: String,
    },
    Ambiguous {
        line: usize,
        names: Vec<&'static str>,
    },
    Duplicate {
        phrase: &'static str,
        first_line: usize,
        second_line: usize,
    },
    Unclosed {
        line: usize,
    },
    OpenQuote {
        line: usize,
    },
}

/// A line up to its comment. On a `run` line a `#` between quotes is text.
fn without_comment(line: &str) -> &str {
    let token = line.split_whitespace().next().unwrap_or("");
    let plain = line.split('#').next().unwrap_or("");
    if !matches!(match_phrase(token), Match::One("run")) {
        return plain;
    }
    let mut quote = None;
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (None, '#') => return &line[..at],
            (None, '\'' | '"') => quote = Some(c),
            (None | Some('"'), '\\') => {
                chars.next();
            }
            (Some(open), _) if c == open => quote = None,
            _ => {}
        }
    }
    line
}

/// The words of a one-line `run`, with quotes read as a shell reads them and
/// nothing expanded. None when a quote is not closed.
pub fn split_words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_with(String::new);
            }
            (Some(open), c) if c == open => quote = None,
            (None, '\\') => word.get_or_insert_with(String::new).push(chars.next().unwrap_or('\\')),
            (Some('"'), '\\') => {
                let escaped = chars.next_if(|next| matches!(next, '"' | '\\'));
                word.get_or_insert_with(String::new).push(escaped.unwrap_or('\\'));
            }
            (_, c) => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// The line that `split_words` reads as these words.
pub fn join_words(words: &[String]) -> String {
    let quoted = |word: &String| {
        let special = |c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '\\' | '#');
        if !word.is_empty() && !word.contains(special) {
            word.clone()
        } else if word.contains(['"', '\\']) && !word.contains('\'') {
            format!("'{word}'")
        } else {
            format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    words.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

pub fn lex(text: &str) -> Result<Vec<Phrase>, LexError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut phrases = Vec::new();
    let mut seen: Vec<(&'static str, usize)> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = index + 1;
        let code = without_comment(lines[index]).trim();
        if code.is_empty() {
            index += 1;
            continue;
        }
        let (token, value) = code.split_once(char::is_whitespace).unwrap_or((code, ""));
        let name = match match_phrase(token) {
            Match::One(name) => name,
            Match::None => {
                return Err(LexError::Unknown {
                    line,
                    token: token.to_string(),
                })
            }
            Match::Ambiguous(names) => return Err(LexError::Ambiguous { line, names }),
        };
        if name == "run" && value.trim() == "\"\"\"" {
            let start = line;
            index += 1;
            let mut body = Vec::new();
            let mut closed = false;
            while index < lines.len() {
                if lines[index].trim() == "\"\"\"" {
                    closed = true;
                    index += 1;
                    break;
                }
                body.push(lines[index]);
                index += 1;
            }
            if !closed {
                return Err(LexError::Unclosed { line: start });
            }
            remember(&mut seen, name, start)?;
            phrases.push(Phrase {
                line: start,
                name,
                value: body.join("\n"),
                script: true,
            });
            continue;
        }
        if name == "run" && split_words(value).is_none() {
            return Err(LexError::OpenQuote { line });
        }
        remember(&mut seen, name, line)?;
        phrases.push(Phrase {
            line,
            name,
            value: value.trim().to_string(),
            script: false,
        });
        index += 1;
    }
    Ok(phrases)
}

fn remember(
    seen: &mut Vec<(&'static str, usize)>,
    name: &'static str,
    line: usize,
) -> Result<(), LexError> {
    if name == "with" {
        return Ok(());
    }
    if let Some((_, first_line)) = seen.iter().find(|(seen_name, _)| *seen_name == name) {
        return Err(LexError::Duplicate {
            phrase: name,
            first_line: *first_line,
            second_line: line,
        });
    }
    seen.push((name, line));
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GpuShape {
    pub count: u32,
    pub kind: String,
}

pub fn parse_for(input: &str) -> Result<std::time::Duration, ()> {
    let input = input.trim();
    let (number, unit) = input
        .split_once(' ')
        .map(|(n, u)| (n, u))
        .or_else(|| {
            let split = input.find(|c: char| c.is_ascii_alphabetic())?;
            Some((&input[..split], &input[split..]))
        })
        .ok_or(())?;
    let count: u64 = number.parse().map_err(|_| ())?;
    let seconds = match unit {
        "h" | "hour" | "hours" => count.checked_mul(60 * 60).ok_or(())?,
        "m" | "minute" | "minutes" => count.checked_mul(60).ok_or(())?,
        _ => return Err(()),
    };
    Ok(std::time::Duration::from_secs(seconds))
}

pub fn parse_on(input: &str) -> Result<GpuShape, ()> {
    let input = input.trim();
    if let Some((count, kind)) = input.split_once(|c: char| c == 'x' || c == 'X') {
        if !kind.is_empty() && !kind.contains('x') && !kind.contains('X') {
            let count: u32 = count.parse().map_err(|_| ())?;
            if count > 0 {
                return Ok(GpuShape {
                    count,
                    kind: kind.to_string(),
                });
            }
        }
    }
    let mut parts = input.split_whitespace();
    let first = parts.next().ok_or(())?;
    match parts.next() {
        None => Ok(GpuShape {
            count: 1,
            kind: first.to_string(),
        }),
        Some(kind) if parts.next().is_none() => {
            let count: u32 = first.parse().map_err(|_| ())?;
            if count == 0 || kind.is_empty() {
                return Err(());
            }
            Ok(GpuShape {
                count,
                kind: kind.to_string(),
            })
        }
        _ => Err(()),
    }
}

pub fn parse_with(input: &str) -> Result<(String, String), ()> {
    let (key, value) = input.split_once('=').ok_or(())?;
    if key.is_empty() {
        return Err(());
    }
    Ok((key.to_string(), value.to_string()))
}

pub fn parse_across(input: &str) -> Result<u32, ()> {
    let count: u32 = input.trim().parse().map_err(|_| ())?;
    if count == 0 {
        Err(())
    } else {
        Ok(count)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Match {
    One(&'static str),
    None,
    Ambiguous(Vec<&'static str>),
}

pub const VERBS: &[&str] = &[
    "run", "status", "logs", "cancel", "watch", "explain", "debug", "attach",
];

pub const PHRASES: &[&str] = &[
    "run", "on", "across", "for", "use", "name", "into", "with", "team", "dir", "project",
    "group",
];

const VERB_SYNONYMS: &[(&str, &str)] = &[("ssh", "attach"), ("stop", "cancel")];

const PHRASE_SYNONYMS: &[(&str, &str)] = &[("from", "use"), ("as", "name")];

pub fn match_verb(token: &str) -> Match {
    match_token(token, VERBS, VERB_SYNONYMS)
}

pub fn match_phrase(token: &str) -> Match {
    match_token(token.trim_start_matches('-'), PHRASES, PHRASE_SYNONYMS)
}

fn match_token(token: &str, names: &[&'static str], synonyms: &[(&str, &'static str)]) -> Match {
    let mut hits: Vec<&'static str> = names
        .iter()
        .copied()
        .filter(|name| name.starts_with(token))
        .collect();
    match hits.len() {
        1 => Match::One(hits.remove(0)),
        n if n > 1 => Match::Ambiguous(hits),
        _ => synonyms
            .iter()
            .find(|(word, _)| *word == token)
            .map(|(_, canonical)| Match::One(*canonical))
            .unwrap_or(Match::None),
    }
}
