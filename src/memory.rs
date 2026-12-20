//! Keeping the process small. risland idles for days with many threads,
//! each allocating a little now and then, which glibc's defaults turn into
//! memory that is held but unused.

/// Call first thing in `main`, before any thread starts.
pub fn tune() {
    // Transparent huge pages back each touched 2 MiB stretch of the heap
    // with a whole huge page. That suits big working sets; for small,
    // scattered allocations it mostly holds memory nobody uses.
    // SAFETY: PR_SET_THP_DISABLE takes integer arguments and touches no
    // memory of ours.
    let _ = unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0) };

    // glibc gives threads their own heaps, up to eight per core, and each
    // keeps what it once used. Two are plenty for a status island.
    #[cfg(target_env = "gnu")]
    // SAFETY: mallopt only adjusts allocator settings; called before any
    // other thread exists.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

/// Hands memory freed since the last call back to the system. glibc keeps
/// it otherwise, so a one-off burst, such as decoding album art, would stay
/// in the process for as long as it runs.
pub fn release() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim only returns free memory; it is thread-safe.
    unsafe {
        libc::malloc_trim(0);
    }
}
