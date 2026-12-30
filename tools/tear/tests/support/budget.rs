use tear_pbt::{property, runner::PropInput};

// Disk round trips and multi-frame renders can take 900 ms a case on Windows CI.
// Tear defaults to 300 ms per case. Keep the full search under a finite deadline.
#[track_caller]
pub(super) fn check<G: PropInput>(inputs: G, check: impl Fn(G::Value)) {
    let runs = std::env::var("PBT_MAX_RUNS")
        .ok()
        .and_then(|n| n.trim().parse::<u64>().ok())
        .unwrap_or(100);
    let budget_ms = runs.saturating_mul(1_500).max(30_000);
    property(inputs, |_, value| check(value))
        .total_generation_timeout_ms(Some(budget_ms))
        .check();
}
