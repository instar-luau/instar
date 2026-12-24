use std::{panic, sync::LazyLock, thread};

use rayon::{ThreadPool, ThreadPoolBuilder};

const STACK_SIZE: usize = 8 << 20;

static POOL: LazyLock<ThreadPool> = LazyLock::new(|| {
    ThreadPoolBuilder::new()
        .num_threads(rayon::current_num_threads())
        .stack_size(STACK_SIZE)
        .build()
        .expect("threads that read projects did not start")
});

pub(crate) fn run<Output: Send>(work: impl FnOnce() -> Output + Send) -> Output {
    let pool = &*POOL;

    thread::scope(|scope| scope.spawn(|| pool.install(work)).join())
        .unwrap_or_else(|payload| panic::resume_unwind(payload))
}
