use std::process::Child;
use std::sync::{Mutex, OnceLock};

pub struct Job {
    pub id: usize,
    pub child: Child,
    pub command: String,
    pub status: String,
}

pub fn jobs_registry() -> &'static Mutex<Vec<Job>> {
    static REGISTRY: OnceLock<Mutex<Vec<Job>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn add_job(child: Child, command: String) -> usize {
    let mut registry = jobs_registry().lock().unwrap();
    let id = registry.iter().map(|j| j.id).max().unwrap_or(0) + 1;

    registry.push(Job {
        id,
        child,
        command,
        status: "Running".to_string(),
    });

    id
}

pub fn reap_jobs() {
    let mut registry = jobs_registry().lock().unwrap();
    let total_jobs = registry.len();
    let mut needs_cleanup = false;

    for (index, job) in registry.iter_mut().enumerate() {
        if let Ok(Some(_status)) = job.child.try_wait() {
            job.status = "Done".to_string();
            needs_cleanup = true;

            let marker = if index == total_jobs - 1 {
                "+"
            } else if total_jobs > 1 && index == total_jobs - 2 {
                "-"
            } else {
                " "
            };

            let status_padded = format!("{:<24}", job.status);
            let display_cmd = job.command.trim_end_matches(" &");

            println!("[{}]{} {}{}", job.id, marker, status_padded, display_cmd);
        }
    }

    if needs_cleanup {
        registry.retain(|job| job.status != "Done");
    }
}

/// Returns a point-in-time snapshot of running jobs: (job_id, pid, command).
/// The registry lock is acquired and released immediately so callers do not
/// hold it across any blocking operation.
pub fn get_all_jobs() -> Vec<(usize, u32, String)> {
    let registry = jobs_registry().lock().unwrap();
    registry
        .iter()
        .map(|j| (j.id, j.child.id(), j.command.clone()))
        .collect()
}

/// Removes the job with `job_id` from the registry and returns its Child handle
/// so the caller can bring it to the foreground and wait on it without holding
/// the registry lock during the blocking wait.
pub fn take_job(job_id: usize) -> Option<std::process::Child> {
    let mut registry = jobs_registry().lock().unwrap();
    let pos = registry.iter().position(|j| j.id == job_id)?;
    let job = registry.remove(pos);
    Some(job.child)
}
