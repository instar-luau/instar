use mimalloc::MiMalloc;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

#[cfg(target_os = "linux")]
pub(crate) fn avoid_huge_pages() {
    // SAFETY: This only changes how the kernel backs memory that is touched later.
    let status = unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0) };

    if status != 0 {
        tracing::debug!("The kernel does not allow turning huge pages off.");
    }
}
