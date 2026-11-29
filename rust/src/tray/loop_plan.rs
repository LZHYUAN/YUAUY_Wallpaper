use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Quit,
    Tick,
    Wait(u32),
}

pub(super) fn next_step(now: Duration, deadline: Option<Duration>, limit: Duration) -> Step {
    if now >= limit {
        return Step::Quit;
    }
    let wake = deadline.map_or(limit, |due| due.min(limit));
    if wake <= now {
        return Step::Tick;
    }
    Step::Wait(wait_millis(wake - now))
}

pub(super) fn wait_millis(delay: Duration) -> u32 {
    // Round up to avoid a zero-timeout spin and reserve u32::MAX (INFINITE).
    delay
        .as_nanos()
        .div_ceil(1_000_000)
        .min(u128::from(u32::MAX - 1)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn idle_waits_for_the_runtime_deadline_or_smoke_limit() {
        assert_eq!(next_step(SECOND, None, SECOND * 10), Step::Wait(9000));
        assert_eq!(
            next_step(SECOND, Some(SECOND * 2), SECOND * 10),
            Step::Wait(1000)
        );
        assert_eq!(
            next_step(SECOND, Some(SECOND * 11), SECOND * 10),
            Step::Wait(9000)
        );
        assert_eq!(
            next_step(SECOND, Some(SECOND + Duration::from_nanos(1)), SECOND * 10),
            Step::Wait(1)
        );
    }

    #[test]
    fn due_deadline_ticks_and_smoke_limit_wins_even_if_runtime_is_due() {
        assert_eq!(next_step(SECOND, Some(SECOND), SECOND * 10), Step::Tick);
        assert_eq!(next_step(SECOND * 2, Some(SECOND), SECOND * 10), Step::Tick);
        assert_eq!(
            next_step(SECOND * 10, Some(SECOND), SECOND * 10),
            Step::Quit
        );
    }
}
