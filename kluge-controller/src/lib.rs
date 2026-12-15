use kluge_check::{AdmitView, Diagnostic, FsView, NodeFact, Spec};
use std::io::{Read, Write};

mod store;
pub use store::{spill_bytes, TeamStore};

pub struct Run {
    pub spec: Spec,
    pub view: AdmitView,
    pub nodes: Vec<NodeFact>,
    pub quota: u32,
    pub fs: FsView,
}

pub struct Admission {
    pub accepted: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub summary: String,
}

pub fn handle_check(method: &str, body: &str, run: &Run) -> (u16, String) {
    if method != "POST" {
        return (400, "not a spec".to_string());
    }
    let value: serde_json::Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return (400, "not a spec".to_string()),
    };
    let spec = match value.get("text").and_then(|item| item.as_str()) {
        Some(text) => match resolve_text(text) {
            Ok(spec) => spec,
            Err(diagnostics) => {
                return (
                    200,
                    serde_json::to_string(&diagnostics).unwrap_or_else(|_| "[]".to_string()),
                )
            }
        },
        None => match serde_json::from_value(value) {
            Ok(spec) => spec,
            Err(_) => return (400, "not a spec".to_string()),
        },
    };
    let mut checked = Run {
        spec,
        view: run.view.clone(),
        nodes: run.nodes.clone(),
        quota: run.quota,
        fs: run.fs.clone(),
    };
    let _ = &mut checked;
    let decision = admit(&checked);
    (
        200,
        serde_json::to_string(&decision.diagnostics).unwrap_or_else(|_| "[]".to_string()),
    )
}

pub struct Store {
    pub created: Vec<String>,
}

pub fn reconcile(run: &Run, store: &mut Store) {
    if !admit(run).accepted {
        return;
    }
    let name = run.spec.name.clone().unwrap_or_else(|| "kluge".to_string());
    if store
        .created
        .iter()
        .any(|yaml| yaml.contains(&format!("name: {name}")))
    {
        return;
    }
    store.created.push(kluge_check::render_workload(&run.spec));
}

#[derive(Default)]
pub struct MemoryCluster {
    pub created: Vec<String>,
    pub deleted: Vec<String>,
    pub site: kluge_check::Site,
}

pub struct StoredRun {
    pub name: String,
    pub yaml: String,
    pub log: String,
    pub deleted: bool,
    pub state: String,
    pub gpus: u64,
    pub started: std::time::SystemTime,
    pub explain: String,
    /// The machine count.
    pub across: u32,
    /// The wall time asked for, in seconds. 0 when it is not known.
    pub wall: u64,
}

pub struct State {
    pub context: Run,
    pub runs: Vec<StoredRun>,
    pub cluster: MemoryCluster,
    pub apiserver: Option<String>,
    /// The team root offered to the laptop. None when `volume.cache` is empty.
    pub store: Option<std::sync::Arc<TeamStore>>,
}

pub struct Handle {
    pub addr: std::net::SocketAddr,
    pub state: std::sync::Arc<std::sync::Mutex<State>>,
}

pub struct HttpCluster {
    pub base: String,
}

impl HttpCluster {
    pub fn create(&self, yaml: &str) -> Result<(), String> {
        for doc in yaml.split("\n---\n") {
            let path = if doc.contains("kind: JobSet") {
                "/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets"
            } else if doc.contains("kind: ConfigMap") {
                "/api/v1/namespaces/kluge/configmaps"
            } else {
                "/apis/batch/v1/namespaces/kluge/jobs"
            };
            post_text(&self.base, path, doc)?;
        }
        Ok(())
    }
}

pub fn patch_webhook(base: &str, bundle: &str) -> Result<(), String> {
    let body = serde_json::json!([{
        "op": "add",
        "path": "/webhooks/0/clientConfig/caBundle",
        "value": bundle,
    }])
    .to_string();
    request(
        base,
        "PATCH",
        "/apis/admissionregistration.k8s.io/v1/validatingwebhookconfigurations/kluge-runs",
        Some("application/json-patch+json"),
        &body,
    )
    .map(|_| ())
}

pub fn poll_once(base: &str, state: &mut State) -> Result<(), String> {
    let nodes = http_get(base, "/api/v1/nodes")?;
    let pods = http_get(base, "/api/v1/pods")?;
    let runs = http_get(base, "/apis/kluge.dev/v1/namespaces/kluge/runs")?;
    apply_pool(state, &nodes, &pods)?;
    let live = Live {
        jobs: list_of(base, "/apis/batch/v1/namespaces/kluge/jobs", "JobList")?,
        jobsets: list_of(
            base,
            "/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets",
            "JobSetList",
        )?,
        workloads: list_of(
            base,
            "/apis/kueue.x-k8s.io/v1beta1/namespaces/kluge/workloads",
            "WorkloadList",
        )?,
        pods: items_of(&pods, "PodList"),
    };
    rebuild_runs(state, &live);
    let list: serde_json::Value = serde_json::from_str(&runs).map_err(|err| err.to_string())?;
    for item in list
        .get("items")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        let Some(text) = item.pointer("/spec/text").and_then(|value| value.as_str()) else {
            continue;
        };
        let Ok(phrases) = kluge_check::lex(text) else {
            continue;
        };
        let Ok(spec) = kluge_check::resolve(&[], &phrases, &[]) else {
            continue;
        };
        let name = spec.name.clone().unwrap_or_else(|| "kluge".to_string());
        if live.owner_of(&name).is_some() {
            // The Job or JobSet is already there. Do not post a second one.
            continue;
        }
        if state.runs.iter().any(|run| run.name == name && run.deleted) {
            // Cancelled. The Run object stays as the record.
            continue;
        }
        let run = Run {
            spec,
            view: state.context.view.clone(),
            nodes: state.context.nodes.clone(),
            quota: state.context.quota,
            fs: state.context.fs.clone(),
        };
        let before = state.cluster.created.len();
        if sync(&run, &mut state.cluster) && state.cluster.created.len() > before {
            let yaml = state.cluster.created.last().cloned().unwrap_or_default();
            let refused = match state.apiserver.clone() {
                Some(base) => HttpCluster { base }.create(&yaml).err(),
                None => None,
            };
            if !state.runs.iter().any(|item| item.name == name) {
                let explain = refused.unwrap_or_else(|| explain_of(&admit(&run)));
                push_run(state, &run.spec, yaml, explain);
            }
        }
    }
    read_states(state, &live);
    Ok(())
}

/// What one poll read from the `kluge` namespace.
struct Live {
    jobs: Vec<serde_json::Value>,
    jobsets: Vec<serde_json::Value>,
    workloads: Vec<serde_json::Value>,
    pods: Vec<serde_json::Value>,
}

impl Live {
    /// The JobSet, or the Job with no owner, that is this run.
    fn owner_of(&self, name: &str) -> Option<(&serde_json::Value, bool)> {
        let named = |item: &&serde_json::Value| {
            item.pointer("/metadata/name").and_then(|value| value.as_str()) == Some(name)
        };
        if let Some(jobset) = self.jobsets.iter().find(named) {
            return Some((jobset, true));
        }
        self.jobs
            .iter()
            .filter(|job| job.pointer("/metadata/ownerReferences").is_none())
            .find(named)
            .map(|job| (job, false))
    }

    fn pods_of(&self, name: &str) -> Vec<&serde_json::Value> {
        self.pods
            .iter()
            .filter(|pod| {
                pod.pointer("/metadata/namespace").and_then(|value| value.as_str())
                    == Some("kluge")
            })
            .filter(|pod| {
                ["batch.kubernetes.io/job-name", "jobset.sigs.k8s.io/jobset-name"]
                    .iter()
                    .any(|label| {
                        pod.pointer("/metadata/labels")
                            .and_then(|labels| labels.get(label))
                            .and_then(|value| value.as_str())
                            == Some(name)
                    })
            })
            .collect()
    }

    fn workload_of(&self, name: &str) -> Option<&serde_json::Value> {
        self.workloads.iter().find(|workload| {
            workload
                .pointer("/metadata/ownerReferences/0/name")
                .and_then(|value| value.as_str())
                == Some(name)
        })
    }

    /// The spec's rule: the Job's or JobSet's condition, then a running pod.
    fn state_of(&self, name: &str) -> Option<&'static str> {
        let (owner, jobset) = self.owner_of(name)?;
        let done = if jobset { "Completed" } else { "Complete" };
        let holds = |kind: &str| {
            owner
                .pointer("/status/conditions")
                .and_then(|value| value.as_array())
                .into_iter()
                .flatten()
                .any(|condition| {
                    condition.get("type").and_then(|value| value.as_str()) == Some(kind)
                        && condition.get("status").and_then(|value| value.as_str()) == Some("True")
                })
        };
        if holds("Failed") {
            return Some("failed");
        }
        if holds(done) {
            return Some("succeeded");
        }
        let running = self.pods_of(name).iter().any(|pod| {
            pod.pointer("/status/phase").and_then(|value| value.as_str()) == Some("Running")
        });
        Some(if running { "running" } else { "pending" })
    }
}

/// Delete the run's JobSet or Job, then its ConfigMap. Gone already is fine.
fn cancel_live(base: &str, name: &str) -> Result<(), String> {
    let jobset = format!("/apis/jobset.x-k8s.io/v1alpha2/namespaces/kluge/jobsets/{name}");
    let owner = if http_get(base, &jobset).is_ok() {
        jobset
    } else {
        format!("/apis/batch/v1/namespaces/kluge/jobs/{name}")
    };
    let files = format!("/api/v1/namespaces/kluge/configmaps/{name}-kluge");
    for path in [format!("{owner}?propagationPolicy=Background"), files] {
        match request(base, "DELETE", &path, None, "") {
            Err(err) if !err.starts_with("404") => return Err(err),
            _ => {}
        }
    }
    Ok(())
}

/// The log of the run's rank-0 pod, read now. Empty when there is no pod
/// or it has not started.
fn pod_log(base: &str, name: &str) -> String {
    let pods = list_of(base, "/api/v1/namespaces/kluge/pods", "PodList").unwrap_or_default();
    let label = |pod: &serde_json::Value, key: &str| {
        pod.pointer("/metadata/labels")
            .and_then(|labels| labels.get(key))
            .and_then(|value| value.as_str())
            .map(str::to_string)
    };
    let pod = pods.iter().find(|pod| {
        if label(pod, "jobset.sigs.k8s.io/jobset-name").as_deref() == Some(name) {
            return label(pod, "jobset.sigs.k8s.io/job-index").as_deref() == Some("0");
        }
        label(pod, "batch.kubernetes.io/job-name").as_deref() == Some(name)
    });
    let Some(pod) = pod.and_then(|pod| pod.pointer("/metadata/name")?.as_str()) else {
        return String::new();
    };
    http_get(base, &format!("/api/v1/namespaces/kluge/pods/{pod}/log")).unwrap_or_default()
}

fn items_of(body: &str, kind: &str) -> Vec<serde_json::Value> {
    let Ok(list) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    if list.get("kind").and_then(|value| value.as_str()) != Some(kind) {
        return Vec::new();
    }
    list.get("items")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default()
}

fn list_of(base: &str, path: &str, kind: &str) -> Result<Vec<serde_json::Value>, String> {
    Ok(items_of(&http_get(base, path)?, kind))
}

fn gpus_in(pod_spec: Option<&serde_json::Value>) -> u64 {
    pod_spec
        .and_then(|spec| spec.get("containers"))
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|container| container.pointer("/resources/requests/nvidia.com~1gpu"))
        .filter_map(|value| value.as_str().and_then(|text| text.parse::<u64>().ok()))
        .sum()
}

/// After a restart the runs are the Jobs and JobSets that already exist.
fn rebuild_runs(state: &mut State, live: &Live) {
    let jobsets = live.jobsets.iter().map(|item| (item, true));
    let jobs = live
        .jobs
        .iter()
        .filter(|job| job.pointer("/metadata/ownerReferences").is_none())
        .map(|item| (item, false));
    for (item, jobset) in jobsets.chain(jobs) {
        let Some(name) = item.pointer("/metadata/name").and_then(|value| value.as_str()) else {
            continue;
        };
        if state.runs.iter().any(|run| run.name == name) {
            continue;
        }
        let gpus = if jobset {
            item.pointer("/spec/replicatedJobs")
                .and_then(|value| value.as_array())
                .into_iter()
                .flatten()
                .map(|group| {
                    group.get("replicas").and_then(|value| value.as_u64()).unwrap_or(1)
                        * gpus_in(group.pointer("/template/spec/template/spec"))
                })
                .sum()
        } else {
            gpus_in(item.pointer("/spec/template/spec"))
        };
        state.runs.push(StoredRun {
            name: name.to_string(),
            yaml: String::new(),
            log: String::new(),
            deleted: false,
            state: "pending".to_string(),
            gpus,
            started: std::time::SystemTime::now(),
            explain: String::new(),
            across: if jobset {
                item.pointer("/spec/replicatedJobs/0/replicas")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(1) as u32
            } else {
                1
            },
            wall: 0,
        });
    }
}

fn read_states(state: &mut State, live: &Live) {
    for run in state.runs.iter_mut() {
        if run.deleted {
            run.state = "cancelled".to_string();
            continue;
        }
        let Some(now) = live.state_of(&run.name) else {
            continue;
        };
        run.state = now.to_string();
        run.explain.clear();
        if now == "pending" {
            let workload = live
                .workload_of(&run.name)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "{}".to_string());
            let pods = serde_json::json!({ "items": live.pods_of(&run.name) }).to_string();
            run.explain = kluge_check::pending_reason(&workload, &pods).unwrap_or_default();
        }
    }
}

pub fn apply_pool(state: &mut State, node_list: &str, pod_list: &str) -> Result<(), String> {
    state.context.nodes = kluge_check::nodes_from(node_list, pod_list)?;
    Ok(())
}

pub fn sync(run: &Run, cluster: &mut MemoryCluster) -> bool {
    if !admit(run).accepted {
        return false;
    }
    let name = run.spec.name.clone().unwrap_or_else(|| "kluge".to_string());
    let marker = format!("name: {name}\n");
    if cluster.created.iter().any(|yaml| yaml.contains(&marker)) {
        return true;
    }
    let site = kluge_check::Site {
        root: Some(run.fs.root.clone()),
        ..cluster.site.clone()
    };
    cluster
        .created
        .push(kluge_check::render_at(&run.spec, "kluge", 0, &site));
    let _ = name;
    true
}

pub fn open(context: Run) -> std::io::Result<Handle> {
    open_on("127.0.0.1:0", context)
}

pub fn open_on(bind: &str, context: Run) -> std::io::Result<Handle> {
    let listener = std::net::TcpListener::bind(bind)?;
    let addr = listener.local_addr()?;
    let state = std::sync::Arc::new(std::sync::Mutex::new(State {
        context,
        runs: Vec::new(),
        cluster: MemoryCluster::default(),
        apiserver: None,
        store: None,
    }));
    let shared = std::sync::Arc::clone(&state);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if let Ok(mut stream) = stream {
                let shared = std::sync::Arc::clone(&shared);
                let _ = std::thread::spawn(move || {
                    answer(&mut stream, &shared);
                });
            }
        }
    });
    Ok(Handle { addr, state })
}

pub struct WebhookMaterial {
    pub ca_pem: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub ca_bundle: String,
}

fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn mint_webhook() -> WebhookMaterial {
    install_crypto();
    let mut ca_params = rcgen::CertificateParams::new(Vec::new()).expect("ca params");
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params.distinguished_name = rcgen::DistinguishedName::new();
    ca_params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "kluge-ca");
    let ca_key = rcgen::KeyPair::generate().expect("ca key");
    let ca_cert = ca_params.self_signed(&ca_key).expect("ca cert");
    let mut params = rcgen::CertificateParams::new(vec![
        "kluge-controller.kluge.svc".to_string(),
        "localhost".to_string(),
    ])
    .expect("server params");
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "kluge-controller");
    let key = rcgen::KeyPair::generate().expect("server key");
    let cert = params.signed_by(&key, &ca_cert, &ca_key).expect("server cert");
    let ca_pem = ca_cert.pem();
    WebhookMaterial {
        ca_bundle: base64_encode(ca_pem.as_bytes()),
        ca_pem,
        cert_pem: cert.pem(),
        key_pem: key.serialize_pem(),
    }
}

pub fn open_tls(
    bind: &str,
    material: &WebhookMaterial,
    state: std::sync::Arc<std::sync::Mutex<State>>,
) -> std::io::Result<std::net::SocketAddr> {
    install_crypto();
    let cert = rustls::pki_types::CertificateDer::from(pem_bytes(&material.cert_pem));
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(
        rustls::pki_types::PrivatePkcs8KeyDer::from(pem_bytes(&material.key_pem)),
    );
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::Other, err))?;
    let listener = std::net::TcpListener::bind(bind)?;
    let addr = listener.local_addr()?;
    let config = std::sync::Arc::new(config);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut tcp) = stream else { continue };
            let config = std::sync::Arc::clone(&config);
            let state = std::sync::Arc::clone(&state);
            let _ = std::thread::spawn(move || {
                let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let Ok(mut connection) = rustls::ServerConnection::new(config) else {
                    return;
                };
                let mut tls = rustls::Stream::new(&mut connection, &mut tcp);
                if let Some((method, path, body)) = read_message(&mut tls) {
                    let (status, response) = dispatch(&method, &path, &body, &state);
                    let reason = if status == 200 { "OK" } else { "Bad Request" };
                    let raw = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                        response.len()
                    );
                    let _ = tls.write_all(raw.as_bytes());
                }
            });
        }
    });
    Ok(addr)
}

fn pem_bytes(pem: &str) -> Vec<u8> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    base64_decode(&body).unwrap_or_default()
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut index = 0;
    while index + 3 <= data.len() {
        let n = ((data[index] as u32) << 16)
            | ((data[index + 1] as u32) << 8)
            | data[index + 2] as u32;
        for shift in [18, 12, 6, 0] {
            out.push(TABLE[((n >> shift) & 63) as usize] as char);
        }
        index += 3;
    }
    if index < data.len() {
        let rest = data.len() - index;
        let n = if rest == 1 {
            (data[index] as u32) << 16
        } else {
            ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8)
        };
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if rest == 1 {
            out.push('=');
            out.push('=');
        } else {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
    }
    out
}

fn base64_decode(text: &str) -> Result<Vec<u8>, ()> {
    fn val(byte: u8) -> Result<u8, ()> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index + 4 <= bytes.len() {
        let (a, b, c, d) = (
            bytes[index],
            bytes[index + 1],
            bytes[index + 2],
            bytes[index + 3],
        );
        let (a, b) = (val(a)?, val(b)?);
        out.push((a << 2) | (b >> 4));
        if c != b'=' {
            let c = val(c)?;
            out.push((b << 4) | (c >> 2));
            if d != b'=' {
                out.push((c << 6) | val(d)?);
            }
        }
        index += 4;
    }
    Ok(out)
}

pub fn serve(context: Run) -> std::io::Result<std::net::SocketAddr> {
    Ok(open(context)?.addr)
}

fn dispatch(
    method: &str,
    path: &str,
    body: &str,
    state: &std::sync::Mutex<State>,
) -> (u16, String) {
    let mut state = state.lock().expect("api state");
    // The API server calls the webhook as /admit?timeout=10s.
    let path = path.split('?').next().unwrap_or(path);
    match (method, path) {
        ("POST", "/check") => handle_check(method, body, &state.context),
        ("POST", "/admit") => admit_review(body, &state.context),
        ("POST", "/runs") => post_run(body, &mut state),
        ("GET", "/runs") => (200, runs_json(&state.runs)),
        ("GET", "/pool") => (200, pool_json(&state.context.nodes)),
        ("GET", path) if path.starts_with("/runs/") && path.ends_with("/explain") => {
            let name = &path["/runs/".len()..path.len() - "/explain".len()];
            match state.runs.iter().find(|run| run.name == name && !run.deleted) {
                Some(run) => (200, explain_body(run)),
                None => (404, String::new()),
            }
        }
        ("GET", path) if path.starts_with("/runs/") && path.ends_with("/attach") => {
            let name = &path["/runs/".len()..path.len() - "/attach".len()];
            match state.runs.iter().find(|run| run.name == name && !run.deleted) {
                Some(run) => (200, format!("pod/{}", run.name)),
                None => (404, String::new()),
            }
        }
        ("GET", path) if path.starts_with("/runs/") && path.ends_with("/logs") => {
            let name = &path["/runs/".len()..path.len() - "/logs".len()];
            match state.runs.iter().find(|run| run.name == name) {
                Some(run) => match state.apiserver.as_deref() {
                    Some(base) => (200, pod_log(base, name)),
                    None => (200, run.log.clone()),
                },
                None => (404, String::new()),
            }
        }
        ("DELETE", path) if path.starts_with("/runs/") => {
            let name = path.trim_start_matches("/runs/").to_string();
            if let Some(base) = state.apiserver.clone() {
                if let Err(err) = cancel_live(&base, &name) {
                    return (400, err);
                }
            }
            state.cluster.deleted.push(name.clone());
            if let Some(run) = state.runs.iter_mut().find(|run| run.name == name) {
                run.deleted = true;
                run.state = "cancelled".to_string();
                run.explain.clear();
            }
            (200, name)
        }
        _ => (404, String::new()),
    }
}

fn post_run(body: &str, state: &mut State) -> (u16, String) {
    let spec: Spec = match serde_json::from_str(body) {
        Ok(spec) => spec,
        Err(err) => return (400, err.to_string()),
    };
    let name = spec.name.clone().unwrap_or_else(|| "kluge".to_string());
    let run = Run {
        spec,
        view: state.context.view.clone(),
        nodes: state.context.nodes.clone(),
        quota: state.context.quota,
        fs: state.context.fs.clone(),
    };
    if !sync(&run, &mut state.cluster) {
        let decision = admit(&run);
        return (
            400,
            serde_json::to_string(&decision.diagnostics).unwrap_or_else(|_| "[]".to_string()),
        );
    }
    if !state.runs.iter().any(|item| item.name == name) {
        let yaml = state.cluster.created.last().cloned().unwrap_or_default();
        let refused = match state.apiserver.clone() {
            Some(base) => HttpCluster { base }.create(&yaml).err(),
            None => None,
        };
        let explain = refused.unwrap_or_else(|| explain_of(&admit(&run)));
        push_run(state, &run.spec, yaml, explain);
    }
    (200, serde_json::json!({ "name": name }).to_string())
}

fn push_run(state: &mut State, spec: &Spec, yaml: String, explain: String) {
    if let Some(store) = &state.store {
        let name = spec.name.as_deref().unwrap_or("kluge");
        store.remember(name, spec.dir.as_deref(), spec.into.as_deref());
    }
    let per = spec.on.as_ref().map(|shape| shape.count).unwrap_or(0);
    state.runs.push(StoredRun {
        name: spec.name.clone().unwrap_or_else(|| "kluge".to_string()),
        yaml,
        log: String::new(),
        deleted: false,
        state: "pending".to_string(),
        gpus: u64::from(per) * u64::from(spec.across.max(1)),
        started: std::time::SystemTime::now(),
        explain,
        across: spec.across.max(1),
        wall: spec.duration.map(|wall| wall.as_secs()).unwrap_or(0),
    });
}

fn explain_body(run: &StoredRun) -> String {
    let diagnostic = kluge_check::Diagnostic {
        code: kluge_check::Code::PoolWaiting,
        severity: kluge_check::Severity::Note,
        message: run.explain.clone(),
        span: kluge_check::Span {
            file: run.name.clone(),
            line: 1,
            column: 1,
            text: run.name.clone(),
            label: None,
        },
        notes: Vec::new(),
        suggestions: Vec::new(),
    };
    serde_json::to_string(&diagnostic).unwrap_or_else(|_| run.explain.clone())
}

fn explain_of(decision: &Admission) -> String {
    decision
        .diagnostics
        .iter()
        .find(|item| item.severity == kluge_check::Severity::Note)
        .map(|item| item.message.clone())
        .unwrap_or_default()
}

/// The machines last read, grouped by kind and size, in the order first seen.
fn pool_json(nodes: &[NodeFact]) -> String {
    let mut pool: Vec<(String, u32, u32)> = Vec::new();
    for node in nodes {
        match pool.iter_mut().find(|(kind, gpus, _)| *kind == node.kind && *gpus == node.gpus) {
            Some(machine) => machine.2 += 1,
            None => pool.push((node.kind.clone(), node.gpus, 1)),
        }
    }
    let rows: Vec<_> = pool
        .iter()
        .map(|(kind, gpus, count)| serde_json::json!({ "kind": kind, "gpus": gpus, "count": count }))
        .collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_string())
}

fn runs_json(runs: &[StoredRun]) -> String {
    let now = std::time::SystemTime::now();
    let rows: Vec<_> = runs
        .iter()
        .map(|run| {
            let age = now
                .duration_since(run.started)
                .map(|wait| wait.as_secs())
                .unwrap_or(0);
            serde_json::json!({
                "name": run.name,
                "state": run.state,
                "gpus": run.gpus,
                "age": age,
                "explain": run.explain,
                "across": run.across,
                "for": run.wall,
            })
        })
        .collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_string())
}

fn http_get(base: &str, path: &str) -> Result<String, String> {
    request(base, "GET", path, None, "")
}

fn post_text(base: &str, path: &str, body: &str) -> Result<(), String> {
    request(base, "POST", path, Some("application/yaml"), body).map(|_| ())
}

fn request(
    base: &str,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    body: &str,
) -> Result<String, String> {
    use std::io::Write;
    let host = base.trim_start_matches("http://");
    let mut stream = std::net::TcpStream::connect(host).map_err(|err| err.to_string())?;
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    if let Some(kind) = content_type {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
    }
    if method != "GET" {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream
        .write_all(format!("{head}{body}").as_bytes())
        .map_err(|err| err.to_string())?;
    let mut raw = Vec::new();
    // A peer that resets after its last byte has still answered.
    let _ = stream.read_to_end(&mut raw);
    let (status, text) = parse_response(&raw)?;
    if status >= 400 {
        return Err(format!("{status} {text}"));
    }
    Ok(text)
}

fn parse_response(raw: &[u8]) -> Result<(u16, String), String> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "no response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = &raw[split + 4..];
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "no status line".to_string())?;
    let is_chunked = head.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        line.starts_with("transfer-encoding:") && line.contains("chunked")
    });
    let body = if is_chunked {
        dechunk(body)?
    } else {
        body.to_vec()
    };
    Ok((status, String::from_utf8_lossy(&body).to_string()))
}

fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| "chunk size is missing".to_string())?;
        let line = String::from_utf8_lossy(&rest[..end]).to_string();
        let digits = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(digits, 16).map_err(|err| err.to_string())?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err("chunk is short".to_string());
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest.get(size + 2..).unwrap_or(&[]);
    }
}

fn admit_review(body: &str, context: &Run) -> (u16, String) {
    let value: serde_json::Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return (400, "not a review".to_string()),
    };
    let uid = value["request"]["uid"].as_str().unwrap_or("").to_string();
    let text = value["request"]["object"]["spec"]["text"]
        .as_str()
        .unwrap_or("");
    let decision = decide_text(text, context);
    let response = serde_json::json!({
        "apiVersion": "admission.k8s.io/v1",
        "kind": "AdmissionReview",
        "response": {
            "uid": uid,
            "allowed": decision.accepted,
            "status": {"message": decision.summary}
        }
    });
    (200, response.to_string())
}

fn decide_text(text: &str, context: &Run) -> Admission {
    let spec = match resolve_text(text) {
        Ok(spec) => spec,
        Err(diagnostics) => return decision_of(diagnostics),
    };
    admit(&Run {
        spec,
        view: context.view.clone(),
        nodes: context.nodes.clone(),
        quota: context.quota,
        fs: context.fs.clone(),
    })
}

/// The sentence as a spec, or the CLI's own diagnostics for why it is not one.
fn resolve_text(text: &str) -> Result<Spec, Vec<kluge_check::Diagnostic>> {
    let diagnostics = kluge_check::check_invariants(text);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    kluge_check::lex(text)
        .ok()
        .and_then(|phrases| kluge_check::resolve(&[], &phrases, &[]).ok())
        .ok_or(diagnostics)
}

/// One request. The storage paths carry files, so their bodies are bytes
/// and are streamed, and they do not hold the state while they copy.
fn answer(stream: &mut std::net::TcpStream, state: &std::sync::Mutex<State>) {
    use std::io::Write as _;
    let Some((head, early)) = read_head(stream) else { return };
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let Ok(rest) = stream.try_clone() else { return };
    let mut body = store::Incoming {
        early: std::io::Cursor::new(early),
        rest,
        left: content_length(&head) as u64,
    };
    let store = state.lock().expect("api state").store.clone();
    let reply = match store {
        Some(store) if TeamStore::routes(&path) => {
            let range = head.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-range").then(|| value.trim().to_string())
            });
            let reply = store.handle(&method, &path, range.as_deref(), &mut body);
            // A refusal can come before the body is read. Closing on unread
            // bytes resets the connection and the client loses the answer.
            let _ = std::io::copy(&mut (&mut body).take(1 << 20), &mut std::io::sink());
            reply
        }
        _ => {
            let mut raw = Vec::new();
            let _ = body.read_to_end(&mut raw);
            let (status, text) = dispatch(&method, &path, &String::from_utf8_lossy(&raw), state);
            store::Reply { status, headers: Vec::new(), body: store::Body::Bytes(text.into_bytes()) }
        }
    };
    let reason = match reply.status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let length = match &reply.body {
        store::Body::Bytes(bytes) => bytes.len() as u64,
        store::Body::File(_, size) => *size,
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\n", reply.status);
    for header in &reply.headers {
        head.push_str(header);
        head.push_str("\r\n");
    }
    head.push_str(&format!("Content-Length: {length}\r\nConnection: close\r\n\r\n"));
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let _ = match reply.body {
        store::Body::Bytes(bytes) => stream.write_all(&bytes),
        store::Body::File(file, size) => std::io::copy(&mut file.take(size), stream).map(|_| ()),
    };
}

/// The head of a request, and the bytes of the body read along with it.
fn read_head(stream: &mut impl Read) -> Option<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 || buf.len() > 1 << 20 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let early = buf.split_off(end + 4);
            return Some((String::from_utf8_lossy(&buf).to_string(), early));
        }
    }
}

fn read_message(stream: &mut impl Read) -> Option<(String, String, String)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let mut header_end = None;
    loop {
        let n = stream.read(&mut tmp).unwrap_or(0);
        if n == 0 && buf.is_empty() {
            return None;
        }
        if n > 0 {
            buf.extend_from_slice(&tmp[..n]);
        }
        if header_end.is_none() {
            header_end = buf.windows(4).position(|window| window == b"\r\n\r\n");
        }
        if let Some(pos) = header_end {
            let headers = String::from_utf8_lossy(&buf[..pos]);
            if buf.len() >= pos + 4 + content_length(&headers) || n == 0 {
                let head = headers.to_string();
                let body = String::from_utf8_lossy(&buf[pos + 4..]).to_string();
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                return Some((method, path, body));
            }
        }
        if n == 0 {
            return None;
        }
    }
}

fn content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

pub fn team_quota(raw: Option<&str>) -> u32 {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.parse().unwrap_or(u32::MAX),
        None => u32::MAX,
    }
}

pub fn admit(run: &Run) -> Admission {
    let mut diagnostics = kluge_check::check_spec(&run.spec);
    diagnostics.extend(kluge_check::check_pool(&run.spec, &run.nodes, run.quota));
    if run.fs.existing.is_empty() {
        // No list was given: the team root is mounted, so stat it.
        if let Some(dir) = run.spec.dir.as_deref() {
            diagnostics.extend(kluge_check::inspect_root(
                std::path::Path::new(&run.fs.root),
                std::path::Path::new(dir),
                run.spec.into.as_deref().map(std::path::Path::new),
            ));
        }
    } else {
        diagnostics.extend(kluge_check::check_paths(&run.spec, &run.fs));
    }
    diagnostics.extend(kluge_check::check_admit(&run.spec, &run.view));
    decision_of(diagnostics)
}

fn decision_of(diagnostics: Vec<kluge_check::Diagnostic>) -> Admission {
    let errors: Vec<_> = diagnostics
        .iter()
        .filter(|item| item.severity == kluge_check::Severity::Error)
        .collect();
    let summary = errors
        .first()
        .map(|item| {
            let code = serde_json::to_value(item.code)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default();
            let command = item
                .suggestions
                .first()
                .map(|suggestion| suggestion.command.clone())
                .unwrap_or_default();
            format!("{code} {command}").trim().to_string()
        })
        .unwrap_or_default();
    Admission {
        accepted: errors.is_empty(),
        diagnostics,
        summary,
    }
}
