//! What the window shows, built from what `kluge load --json` printed.
//! Nothing here draws, and nothing here asks the cluster anything.

/// One kind of machine in the pool, as `GET /pool` reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub kind: String,
    pub gpus: u32,
    pub count: u32,
}

/// One run, as a row of `GET /runs`, with its wait estimate when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// 0 for a run Kluge did not number.
    pub number: u64,
    pub name: String,
    pub state: String,
    pub gpus: u32,
    pub across: u32,
    /// Seconds.
    pub age: u64,
    /// The wall time asked for, in seconds. 0 when it is not known.
    pub wall: u64,
    pub explain: String,
    pub start_hours: Option<f64>,
    pub completion_hours: Option<f64>,
    /// An index into the palette, kept for the life of the window.
    pub color: usize,
}

impl Row {
    /// The name to show. A run the caller may not read has none.
    pub fn title(&self) -> &str {
        if self.name.is_empty() { "private" } else { &self.name }
    }

    /// What names this run and no other: its number, or else its name.
    pub fn key(&self) -> String {
        if self.number == 0 { self.name.clone() } else { self.number.to_string() }
    }

    pub fn running(&self) -> bool {
        self.state == "running"
    }

    pub fn waiting(&self) -> bool {
        self.state == "pending"
    }

    pub fn live(&self) -> bool {
        self.running() || self.waiting()
    }
}

/// One GPU of the pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    Free,
    /// Kept for a waiting large job.
    Held,
    /// Busy with the run at this index of `View::rows`.
    Busy(usize),
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub machines: Vec<Machine>,
    pub cells: Vec<Cell>,
    pub busy: u32,
    pub free: u32,
    pub held: u32,
    pub mine_running: u32,
    pub waiting_gpu_hours: f64,
    /// Live runs first, running before waiting, then the finished ones,
    /// the youngest first.
    pub rows: Vec<Row>,
    /// The selected run's key.
    pub selected: Option<String>,
    /// The selected run's log.
    pub log: String,
    /// What `kluge` said when the last read failed.
    pub error: Option<String>,
    /// True once a read has succeeded.
    pub loaded: bool,
    /// Keys in the order first seen, which is each run's palette index.
    seen: Vec<String>,
}

impl View {
    pub fn total(&self) -> u32 {
        self.machines.iter().map(|machine| machine.gpus * machine.count).sum()
    }

    /// The share of the pool that is busy, 0 to 1.
    pub fn busy_share(&self) -> f32 {
        share(self.busy, self.total())
    }

    /// The share of the pool that is the caller's, 0 to 1.
    pub fn mine_share(&self) -> f32 {
        share(self.mine_running, self.total())
    }

    pub fn selected_row(&self) -> Option<&Row> {
        let name = self.selected.as_deref()?;
        self.rows.iter().find(|row| row.key() == name)
    }

    /// The GPUs each waiting run asks for, as (row index, GPUs).
    pub fn waiting(&self) -> Vec<(usize, u32)> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.waiting())
            .map(|(index, row)| (index, row.gpus))
            .collect()
    }

    /// Take what `kluge load --json` printed, or what it said when it
    /// failed. A failure keeps the last picture and carries the message.
    pub fn read(&mut self, result: Result<&str, &str>) {
        let text = match result {
            Ok(text) => text,
            Err(message) => {
                self.error = Some(message.trim().to_string());
                return;
            }
        };
        let value: serde_json::Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(err) => {
                self.error = Some(format!("kluge load --json: {err}"));
                return;
            }
        };
        let number = |value: &serde_json::Value| value.as_u64().unwrap_or(0);
        let text_of = |value: &serde_json::Value| value.as_str().unwrap_or("").to_string();
        self.machines = value["pool"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|machine| Machine {
                kind: text_of(&machine["kind"]),
                gpus: number(&machine["gpus"]) as u32,
                count: number(&machine["count"]) as u32,
            })
            .collect();
        self.busy = number(&value["cluster"]["busy"]) as u32;
        self.free = number(&value["cluster"]["free"]) as u32;
        self.held = number(&value["cluster"]["held"]) as u32;
        self.mine_running = number(&value["mine"]["running"]) as u32;
        self.waiting_gpu_hours = value["mine"]["waitingGpuHours"].as_f64().unwrap_or(0.0);
        let waits = value["waits"].as_array().cloned().unwrap_or_default();
        let mut rows: Vec<Row> = value["runs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|run| {
                let name = text_of(&run["name"]);
                let run_number = number(&run["number"]);
                let wait = waits
                    .iter()
                    .find(|wait| wait["name"] == name.as_str() && number(&wait["number"]) == run_number);
                Row {
                    number: run_number,
                    color: 0,
                    state: text_of(&run["state"]),
                    gpus: number(&run["gpus"]) as u32,
                    across: number(&run["across"]).max(1) as u32,
                    age: number(&run["age"]),
                    wall: number(&run["for"]),
                    explain: text_of(&run["explain"]),
                    start_hours: wait.and_then(|wait| wait["startHours"].as_f64()),
                    completion_hours: wait.and_then(|wait| wait["completionHours"].as_f64()),
                    name,
                }
            })
            .collect();
        let rank = |row: &Row| match (row.running(), row.waiting()) {
            (true, _) => 0,
            (_, true) => 1,
            _ => 2,
        };
        // Stable: the API's order is kept inside each group, except that
        // the finished runs go youngest first.
        rows.sort_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| if rank(a) == 2 { a.age.cmp(&b.age) } else { std::cmp::Ordering::Equal })
        });
        // A colour for each run, in the order first shown, so the first
        // live runs take the three accents.
        for row in &mut rows {
            let key = row.key();
            if !self.seen.contains(&key) {
                self.seen.push(key.clone());
            }
            row.color = self.seen.iter().position(|seen| *seen == key).unwrap_or(0);
        }
        self.rows = rows;
        self.cells = self.fill();
        if self.selected_row().is_none() {
            self.selected = self.rows.first().map(Row::key);
            self.log.clear();
        }
        self.error = None;
        self.loaded = true;
    }

    /// The cells, filled in the order of the run list. They say how many
    /// GPUs are busy and whose. They do not say which machine.
    fn fill(&self) -> Vec<Cell> {
        let total = self.total() as usize;
        let mut cells = Vec::with_capacity(total);
        for (index, row) in self.rows.iter().enumerate() {
            if row.running() {
                cells.extend(std::iter::repeat(Cell::Busy(index)).take(row.gpus as usize));
            }
        }
        cells.truncate(total);
        let held = (self.held as usize).min(total - cells.len());
        cells.extend(std::iter::repeat(Cell::Held).take(held));
        cells.resize(total, Cell::Free);
        cells
    }

    /// Select a run. This is the only thing a click does.
    pub fn select(&mut self, name: &str) -> bool {
        if self.selected.as_deref() == Some(name) || !self.rows.iter().any(|row| row.key() == name) {
            return false;
        }
        self.selected = Some(name.to_string());
        self.log.clear();
        true
    }
}

fn share(part: u32, whole: u32) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f32 / whole as f32).clamp(0.0, 1.0)
    }
}

/// Seconds as a short age: `42s`, `12m`, `3h 05m`, `2d 4h`.
pub fn age_text(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86_399 => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{}d {}h", seconds / 86_400, seconds % 86_400 / 3600),
    }
}

/// Hours from now as a short wait: `now`, `in 4m`, `in 1h 30m`.
pub fn wait_text(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as u64;
    match minutes {
        0 => "now".to_string(),
        1..=59 => format!("in {minutes}m"),
        _ => format!("in {}h {:02}m", minutes / 60, minutes % 60),
    }
}
