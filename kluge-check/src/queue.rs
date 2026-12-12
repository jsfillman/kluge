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
