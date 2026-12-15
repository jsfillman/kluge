#[derive(Clone, Debug)]
pub struct JobOrder {
    pub name: String,
    pub on: u32,
    pub across: u32,
    pub for_hours: f64,
    pub waited_minutes: u64,
    pub running: bool,
    pub priority: i64,
}

pub struct PoolOffer {
    pub gpus: u32,
}

pub struct QueueConfig {
    pub small_gpu_hours: Option<f64>,
    pub reserve_fraction: Option<f64>,
    pub age_cap_minutes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub name: String,
    pub queue: String,
    pub priority: i64,
    pub held: bool,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub name: String,
    pub expiry: i64,
    pub now: i64,
    pub projects: Vec<String>,
    pub people: Vec<String>,
}

pub struct Claim {
    pub bump: bool,
    pub message: String,
}

impl Window {
    pub fn claim(&self, project: Option<&str>, person: Option<&str>) -> Claim {
        let open = self.now < self.expiry;
        let listed_project = project.is_some_and(|name| self.projects.iter().any(|item| item == name));
        let listed_person = person.is_some_and(|name| self.people.iter().any(|item| item == name));
        if open && listed_project && listed_person {
            Claim {
                bump: true,
                message: String::new(),
            }
        } else {
            Claim {
                bump: false,
                message: format!("window {} did not apply", self.name),
            }
        }
    }
}

pub struct ClaimWork {
    pub project: String,
    pub sentence: String,
    pub dir: String,
    pub into: String,
}

pub struct Evidence {
    pub paths: Vec<String>,
    pub commits: Vec<String>,
    pub admin_paths: Vec<String>,
    pub admin_keywords: Vec<String>,
}

pub struct Decision {
    pub applies: bool,
    pub because: String,
}

pub fn review(claim: &ClaimWork, evidence: &Evidence) -> Decision {
    let _ = (&claim.project, &claim.sentence, &claim.dir, &claim.into);
    let mut used = Vec::new();
    for path in &evidence.paths {
        if evidence.admin_paths.iter().any(|admin| path.starts_with(admin)) {
            used.push(path.clone());
        }
    }
    for subject in &evidence.commits {
        if evidence
            .admin_keywords
            .iter()
            .any(|word| subject.contains(word))
        {
            used.push(subject.clone());
        }
    }
    if used.is_empty() {
        let shown = evidence
            .paths
            .first()
            .or(evidence.commits.first())
            .cloned()
            .unwrap_or_default();
        Decision {
            applies: false,
            because: shown,
        }
    } else {
        Decision {
            applies: true,
            because: used.join(" "),
        }
    }
}

pub fn review_with<F>(claim: &ClaimWork, evidence: &Evidence, plugin: F) -> Decision
where
    F: FnOnce(&ClaimWork, &Evidence) -> Result<Decision, String>,
{
    match plugin(claim, evidence) {
        Ok(decision) => decision,
        Err(_) => Decision {
            applies: false,
            because: "the reviewer failed".to_string(),
        },
    }
}

pub fn bounded_priority(normal: i64, window: i64, applies: bool) -> i64 {
    if applies {
        window.max(normal)
    } else {
        normal
    }
}

pub struct QueuePlan {
    pub jobs: Vec<Assignment>,
    pub reserve_gpus: u32,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadJob {
    pub name: String,
    pub owner: String,
    pub on: u32,
    pub across: u32,
    pub for_hours: f64,
    pub elapsed_hours: f64,
    pub running: bool,
    pub waited_minutes: u64,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadSnapshot {
    pub pool_gpus: u32,
    pub caller: String,
    pub age_cap_minutes: u64,
    pub jobs: Vec<LoadJob>,
}

pub struct WaitLine {
    pub name: String,
    pub start_hours: f64,
    pub completion_hours: f64,
}

pub struct LoadReport {
    pub busy: u32,
    pub free: u32,
    pub held: u32,
    pub mine_running: u32,
    pub mine_waiting_gpu_hours: f64,
    pub waits: Vec<WaitLine>,
}

pub fn load_report(snapshot: &LoadSnapshot) -> LoadReport {
    let orders: Vec<JobOrder> = snapshot
        .jobs
        .iter()
        .map(|job| JobOrder {
            name: job.name.clone(),
            on: job.on,
            across: job.across,
            for_hours: job.for_hours,
            waited_minutes: job.waited_minutes,
            running: job.running,
            priority: if job.running { 1000 } else { 0 },
        })
        .collect();
    let plan = place(
        &orders,
        &PoolOffer {
            gpus: snapshot.pool_gpus,
        },
        &QueueConfig {
            small_gpu_hours: None,
            reserve_fraction: None,
            age_cap_minutes: snapshot.age_cap_minutes,
        },
    );
    let gpus = |job: &LoadJob| job.on.saturating_mul(job.across);
    let busy = snapshot
        .jobs
        .iter()
        .filter(|job| job.running)
        .map(gpus)
        .sum();
    let held = snapshot
        .jobs
        .iter()
        .zip(&plan.jobs)
        .filter(|(_, assignment)| assignment.held)
        .map(|(job, _)| gpus(job))
        .sum();
    let free = snapshot.pool_gpus.saturating_sub(busy).saturating_sub(held);
    let mine_running = snapshot
        .jobs
        .iter()
        .filter(|job| job.running && job.owner == snapshot.caller)
        .map(gpus)
        .sum();
    // The sum of no floats is -0.0.
    let mine_waiting_gpu_hours = 0.0 + snapshot
        .jobs
        .iter()
        .filter(|job| !job.running && job.owner == snapshot.caller)
        .map(|job| job.on as f64 * job.across as f64 * job.for_hours)
        .sum::<f64>();
    let mut waits = Vec::new();
    for (index, job) in snapshot.jobs.iter().enumerate() {
        if job.owner != snapshot.caller {
            continue;
        }
        if job.running {
            waits.push(WaitLine {
                name: job.name.clone(),
                start_hours: 0.0,
                completion_hours: (job.for_hours - job.elapsed_hours).max(0.0),
            });
            continue;
        }
        let queue = plan.jobs[index].queue.as_str();
        let band = if queue == "kluge-small" {
            plan.reserve_gpus.max(1)
        } else {
            snapshot.pool_gpus.saturating_sub(plan.reserve_gpus).max(1)
        };
        let ahead = snapshot
            .jobs
            .iter()
            .take(index)
            .filter(|earlier| !earlier.running)
            .filter(|earlier| {
                plan.jobs
                    .iter()
                    .find(|item| item.name == earlier.name)
                    .is_some_and(|item| item.queue == queue)
            })
            .map(|earlier| earlier.on as f64 * earlier.across as f64 * earlier.for_hours)
            .sum::<f64>();
        // What the running jobs have left is ahead of every waiting job.
        let left = snapshot
            .jobs
            .iter()
            .filter(|other| other.running)
            .map(|other| {
                other.on as f64 * other.across as f64 * (other.for_hours - other.elapsed_hours).max(0.0)
            })
            .sum::<f64>();
        // An empty sum of floats is -0.0. Adding 0.0 makes it 0.0.
        let start = (ahead + left) / band as f64 + 0.0;
        waits.push(WaitLine {
            name: job.name.clone(),
            start_hours: start,
            completion_hours: start + job.for_hours,
        });
    }
    LoadReport {
        busy,
        free,
        held,
        mine_running,
        mine_waiting_gpu_hours,
        waits,
    }
}

pub fn load_page(report: &LoadReport) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><title>Kluge</title></head><body>\n<pre>{}</pre>\n</body></html>\n",
        format_load(report)
    )
}

pub fn format_load(report: &LoadReport) -> String {
    let mut lines = vec![
        "cluster".to_string(),
        format!("busy {}", report.busy),
        format!("free {}", report.free),
        format!("held {}", report.held),
        "mine".to_string(),
        format!("running {}", report.mine_running),
        format!("waiting {:.3}", report.mine_waiting_gpu_hours),
        "waits".to_string(),
    ];
    for wait in &report.waits {
        lines.push(format!(
            "{} {:.3} {:.3}",
            wait.name, wait.start_hours, wait.completion_hours
        ));
    }
    lines.join("\n")
}

pub fn place(waiting: &[JobOrder], pool: &PoolOffer, config: &QueueConfig) -> QueuePlan {
    let small_limit = config.small_gpu_hours.unwrap_or(32.0);
    let fraction = config.reserve_fraction.unwrap_or(0.2);
    let reserve_gpus = (pool.gpus as f64 * fraction).floor() as u32;
    let large_waiting = waiting
        .iter()
        .any(|job| !job.running && gpu_hours(job) > small_limit);
    let running_floor = waiting
        .iter()
        .filter(|job| job.running)
        .map(|job| job.priority)
        .min();
    let jobs = waiting
        .iter()
        .map(|job| assign(job, small_limit, config.age_cap_minutes, large_waiting, running_floor))
        .collect();
    QueuePlan { jobs, reserve_gpus }
}

fn assign(
    job: &JobOrder,
    small_limit: f64,
    age_cap: u64,
    large_waiting: bool,
    running_floor: Option<i64>,
) -> Assignment {
    if job.running {
        return Assignment {
            name: job.name.clone(),
            queue: "kluge".to_string(),
            priority: job.priority,
            held: false,
        };
    }
    let large = gpu_hours(job) > small_limit;
    let queue = if large {
        "kluge"
    } else if large_waiting {
        "kluge-small"
    } else {
        "kluge"
    };
    let mut priority = if large {
        job.waited_minutes.min(age_cap) as i64
    } else {
        1
    };
    if let Some(floor) = running_floor {
        if priority >= floor {
            priority = floor - 1;
        }
    }
    Assignment {
        name: job.name.clone(),
        queue: queue.to_string(),
        priority,
        held: large && job.waited_minutes >= age_cap,
    }
}

fn gpu_hours(job: &JobOrder) -> f64 {
    job.on as f64 * job.across as f64 * job.for_hours
}
