//! The threads that share the core's work.
//!
//! Rayon's own pool has a thread for every core and keeps them all for the life of the process,
//! memory included, once anything ran on it. Long jobs are worth every core, but only while they
//! last; what is done as the user types is small. So a long job brings its threads and takes them
//! away, and the pool that stays can be small.

use rayon::ThreadPoolBuilder;

/// Threads kept for the life of the process by [`keep_few`].
const KEPT: usize = 8;
/// From this many files or pictures on, starting threads for the job costs nothing beside it.
const LONG_JOB: usize = 64;

/// Keeps no more than `KEPT` threads for the life of the process. Called before anything works in
/// parallel; a process that does not call it keeps one for every core.
pub fn keep_few() {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let pool = ThreadPoolBuilder::new().num_threads(cores.min(KEPT)).thread_name(|i| format!("nemora-worker-{i}"));
    if let Err(error) = pool.build_global() {
        eprintln!("[nemora-core] the worker threads: {error}");
    }
}

/// Runs a job over this many things: a long one on threads of its own, one for every core, which
/// end with it.
pub fn run<R: Send>(things: usize, job: impl FnOnce() -> R + Send) -> R {
    if things < LONG_JOB {
        return job();
    }
    match ThreadPoolBuilder::new().thread_name(|i| format!("nemora-job-{i}")).build() {
        Ok(pool) => pool.install(job),
        // No threads to be had: the pool that stays does it.
        Err(_) => job(),
    }
}

#[cfg(test)]
mod tests {
    use rayon::prelude::*;

    use super::{LONG_JOB, run};

    /// The names of the threads a job of this many things ran on.
    fn threads(things: usize) -> Vec<String> {
        let name = |_| std::thread::current().name().unwrap_or_default().to_owned();
        run(things, || (0..things).into_par_iter().map(name).collect())
    }

    #[test]
    fn only_a_long_job_has_threads_of_its_own() {
        assert!(threads(LONG_JOB).iter().all(|name| name.starts_with("nemora-job-")));
        assert!(threads(LONG_JOB - 1).iter().all(|name| !name.starts_with("nemora-job-")));
    }
}
