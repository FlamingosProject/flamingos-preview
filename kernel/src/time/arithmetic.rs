// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bounded conversion between architectural timer ticks and nanoseconds.

use core::num::NonZeroU32;

const NANOS_PER_SEC: u64 = 1_000_000_000;

/// Convert a chunk of a remaining delay to timer ticks, rounding up.
pub fn delay_ticks(remaining_ns: u64, frequency: NonZeroU32, max_timer_ticks: u64) -> u64 {
    let frequency = u64::from(frequency.get());
    let ns_chunk = remaining_ns.min(u64::MAX / frequency);
    (ns_chunk * frequency)
        .div_ceil(NANOS_PER_SEC)
        .min(max_timer_ticks)
}

/// Convert elapsed ticks to whole nanoseconds, retaining fractional
/// nanoseconds in units of 1/frequency of a nanosecond.
pub fn elapsed_nanos(ticks: u64, frequency: NonZeroU32, remainder: &mut u32) -> u64 {
    let frequency = u64::from(frequency.get());
    assert!(u64::from(*remainder) < frequency);

    // Separate whole seconds so the numerator cannot overflow, even for
    // intervals spanning many bounded timer chunks.
    let secs = ticks / frequency;
    let numerator = (ticks % frequency) * NANOS_PER_SEC + u64::from(*remainder);
    *remainder = (numerator % frequency) as u32;

    secs.saturating_mul(NANOS_PER_SEC)
        .saturating_add(numerator / frequency)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_rounds_up_and_is_bounded() {
        let frequency = NonZeroU32::new(62_500_000).unwrap();
        assert_eq!(delay_ticks(0, frequency, u64::MAX), 0);
        assert_eq!(delay_ticks(1, frequency, u64::MAX), 1);
        assert_eq!(delay_ticks(16, frequency, u64::MAX), 1);
        assert_eq!(delay_ticks(17, frequency, u64::MAX), 2);
        assert_eq!(delay_ticks(160, frequency, 5), 5);

        for hz in [1, 19_200_000, 62_500_000, u32::MAX] {
            let frequency = NonZeroU32::new(hz).unwrap();
            let chunk = u64::MAX / u64::from(frequency.get());
            let expected =
                (u128::from(chunk) * u128::from(hz)).div_ceil(u128::from(NANOS_PER_SEC)) as u64;
            assert_eq!(delay_ticks(u64::MAX, frequency, u64::MAX), expected);
        }
    }

    #[test]
    fn fractional_elapsed_time_accumulates() {
        let frequency = NonZeroU32::new(3).unwrap();
        let mut remainder = 0;
        assert_eq!(elapsed_nanos(1, frequency, &mut remainder), 333_333_333);
        assert_eq!(remainder, 1);
        assert_eq!(elapsed_nanos(1, frequency, &mut remainder), 333_333_333);
        assert_eq!(remainder, 2);
        assert_eq!(elapsed_nanos(1, frequency, &mut remainder), 333_333_334);
        assert_eq!(remainder, 0);
    }

    #[test]
    fn elapsed_time_is_bounded_without_overflow() {
        let mut remainder = 0;
        let frequency = NonZeroU32::new(1).unwrap();
        assert_eq!(elapsed_nanos(u64::MAX, frequency, &mut remainder), u64::MAX);

        let frequency = NonZeroU32::new(u32::MAX).unwrap();
        let expected = (u128::from(u64::MAX) * u128::from(NANOS_PER_SEC)) / u128::from(u32::MAX);
        assert_eq!(
            elapsed_nanos(u64::MAX, frequency, &mut remainder),
            expected as u64
        );
    }
}
