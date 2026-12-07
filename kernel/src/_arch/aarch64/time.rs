// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Copyright (c) 2018-2023 Andre Richter <andre.o.richter@gmail.com>

//! Architectural timer primitives.
//!
//! # Orientation
//!
//! Since arch modules are imported into generic modules using the path attribute, the path of this
//! file is:
//!
//! crate::time::arch_time

use crate::{
    bsp::{self, exception},
    warn,
};
use aarch64_cpu::{asm::barrier, registers::*};
use core::{
    num::{NonZeroU32, NonZeroU64, NonZeroU128},
    ops::{Add, Div},
    time::Duration,
};
use tock_registers::interfaces::{ReadWriteable, Readable, Writeable};

//--------------------------------------------------------------------------------------------------
// Private Definitions
//--------------------------------------------------------------------------------------------------

const NANOSEC_PER_SEC: NonZeroU64 = NonZeroU64::new(1_000_000_000).unwrap();

#[derive(Copy, Clone, PartialOrd, PartialEq)]
struct GenericTimerCounterValue(u64);

//--------------------------------------------------------------------------------------------------
// Global instances
//--------------------------------------------------------------------------------------------------

//--------------------------------------------------------------------------------------------------
// Private Code
//--------------------------------------------------------------------------------------------------

pub fn counter_frequency() -> NonZeroU32 {
    // Reading this processor register should always be safe.
    // It is fine if the compiler caches this result, as it
    // should never change.
    let atcf = aarch64_cpu::registers::CNTFRQ_EL0.get();
    u32::try_from(atcf).unwrap().try_into().unwrap()
}

impl GenericTimerCounterValue {
    pub const MAX: Self = GenericTimerCounterValue(u64::MAX);
}

impl Add for GenericTimerCounterValue {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        GenericTimerCounterValue(self.0.wrapping_add(other.0))
    }
}

impl From<GenericTimerCounterValue> for Duration {
    fn from(counter_value: GenericTimerCounterValue) -> Self {
        if counter_value.0 == 0 {
            return Duration::ZERO;
        }

        let frequency: NonZeroU64 = counter_frequency().into();

        // Div<NonZeroU64> implementation for u64 cannot panic.
        let secs = counter_value.0.div(frequency);

        // This is safe, because frequency can never be greater than u32::MAX, which means the
        // largest theoretical value for sub_second_counter_value is (u32::MAX - 1). Therefore,
        // (sub_second_counter_value * NANOSEC_PER_SEC) cannot overflow an u64.
        //
        // The subsequent division ensures the result fits into u32, since the max result is smaller
        // than NANOSEC_PER_SEC. Therefore, just cast it to u32 using `as`.
        let sub_second_counter_value = counter_value.0 % frequency;
        let nanos = (sub_second_counter_value * u64::from(NANOSEC_PER_SEC)).div(frequency) as u32;

        Duration::new(secs, nanos)
    }
}

fn max_duration() -> Duration {
    Duration::from(GenericTimerCounterValue::MAX)
}

impl TryFrom<Duration> for GenericTimerCounterValue {
    type Error = &'static str;

    fn try_from(duration: Duration) -> Result<Self, Self::Error> {
        if duration < resolution() {
            return Ok(GenericTimerCounterValue(0));
        }

        if duration > max_duration() {
            return Err("Conversion error. Duration too big");
        }

        let frequency: u128 = u32::from(counter_frequency()) as u128;
        let duration: u128 = duration.as_nanos();

        // This is safe, because frequency can never be greater than u32::MAX, and
        // (Duration::MAX.as_nanos() * u32::MAX) < u128::MAX.
        let counter_value = (duration * frequency).div(NonZeroU128::from(NANOSEC_PER_SEC));

        // Since we checked above that we are <= max_duration(), just cast to u64.
        Ok(GenericTimerCounterValue(counter_value as u64))
    }
}

#[inline(always)]
fn read_cntpct() -> GenericTimerCounterValue {
    // Prevent that the counter is read ahead of time due to out-of-order execution.
    barrier::isb(barrier::SY);
    let cnt = CNTPCT_EL0.get();

    GenericTimerCounterValue(cnt)
}

//--------------------------------------------------------------------------------------------------
// Public Code
//--------------------------------------------------------------------------------------------------

/// Maximum interval supported by the timer compare's signed tick difference.
pub const MAX_TIMER_TICKS: u64 = i64::MAX as u64;

/// Read the physical counter.
pub fn counter() -> u64 {
    read_cntpct().0
}

/// The timer's resolution.
pub fn resolution() -> Duration {
    Duration::from(GenericTimerCounterValue(1))
}

/// The uptime since power-on of the device.
///
/// This includes time consumed by firmware and bootloaders.
pub fn uptime() -> Duration {
    read_cntpct().into()
}

/// Spin for a given duration.
pub fn spin_for(duration: Duration) {
    let curr_counter_value = read_cntpct();

    let counter_value_delta: GenericTimerCounterValue = match duration.try_into() {
        Err(msg) => {
            warn!("spin_for: {}. Skipping", msg);
            return;
        }
        Ok(val) => val,
    };
    let counter_value_target = curr_counter_value + counter_value_delta;

    // Busy wait.
    //
    // Read CNTPCT_EL0 directly to avoid the ISB that is part of [`read_cntpct`].
    while GenericTimerCounterValue(CNTPCT_EL0.get()) < counter_value_target {}
}

/// The associated IRQ number.
pub const fn timeout_irq() -> exception::asynchronous::IRQNumber {
    bsp::exception::asynchronous::irq_map::ARM_NS_PHYSICAL_TIMER
}

/// Convert an absolute callback deadline to its earliest eligible tick.
pub fn timeout_due_counter(due_time: Duration) -> Option<u64> {
    let frequency = u64::from(counter_frequency().get());
    let seconds = due_time.as_secs().checked_mul(frequency)?;
    // The subsecond portion is bounded by 1e9, so its product fits.
    let fractional_ticks =
        (u64::from(due_time.subsec_nanos()) * frequency).div_ceil(NANOSEC_PER_SEC.get());
    seconds.checked_add(fractional_ticks)
}

/// Program a timer IRQ for an absolute physical counter value.
pub fn set_timeout_irq(counter_value_target: u64) {
    CNTP_CVAL_EL0.set(counter_value_target);

    // Kick off the timer.
    CNTP_CTL_EL0.modify(CNTP_CTL_EL0::ENABLE::SET + CNTP_CTL_EL0::IMASK::CLEAR);
}

/// Conclude a pending timeout IRQ.
pub fn conclude_timeout_irq() {
    // Disable counting. De-asserts the IRQ.
    CNTP_CTL_EL0.modify(CNTP_CTL_EL0::ENABLE::CLEAR);
}

/// Read the currently armed compare value in a test build.
#[cfg(feature = "test_build")]
pub fn test_armed_counter() -> Option<u64> {
    (CNTP_CTL_EL0.is_set(CNTP_CTL_EL0::ENABLE) && !CNTP_CTL_EL0.is_set(CNTP_CTL_EL0::IMASK))
        .then(|| CNTP_CVAL_EL0.get())
}
