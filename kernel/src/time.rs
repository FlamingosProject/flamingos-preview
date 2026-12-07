// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Copyright (c) 2020-2023 Andre Richter <andre.o.richter@gmail.com>

//! Timer primitives.
//!
//! # Resources
//!
//! - <https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust>
//! - <https://doc.rust-lang.org/stable/std/panic/fn.set_hook.html>

#[cfg(target_arch = "aarch64")]
#[path = "_arch/aarch64/time.rs"]
mod arch_time;

mod arithmetic;

use crate::{
    driver, exception,
    exception::asynchronous::IRQNumber,
    synchronization::{IRQSafeNullLock, interface::Mutex},
};
use alloc::{boxed::Box, vec::Vec};
#[cfg(feature = "test_build")]
use core::sync::atomic::AtomicU64;
use core::{
    num::NonZeroU32,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

//--------------------------------------------------------------------------------------------------
// Private Definitions
//--------------------------------------------------------------------------------------------------

struct Timeout {
    due_time: Duration,
    period: Option<Duration>,
    callback: TimeoutCallback,
}

struct OrderedTimeoutQueue {
    // Can be replaced with a BinaryHeap once it's new() becomes const.
    inner: Vec<Timeout>,
    process_deadline: Option<u64>,
}

//--------------------------------------------------------------------------------------------------
// Public Definitions
//--------------------------------------------------------------------------------------------------

/// The callback type used by timer IRQs.
pub type TimeoutCallback = Box<dyn Fn() + Send>;

/// Provides time management functions.
pub struct TimeManager {
    queue: IRQSafeNullLock<OrderedTimeoutQueue>,
    #[cfg(feature = "test_build")]
    test_tick_limit: AtomicU64,
    #[cfg(feature = "test_build")]
    test_expirations: AtomicU64,
}

//--------------------------------------------------------------------------------------------------
// Global instances
//--------------------------------------------------------------------------------------------------

static TIME_MANAGER: TimeManager = TimeManager::new();

//--------------------------------------------------------------------------------------------------
// Private Code
//--------------------------------------------------------------------------------------------------

impl Timeout {
    pub fn is_periodic(&self) -> bool {
        self.period.is_some()
    }

    pub fn refresh(&mut self, now: Duration) {
        if let Some(period) = self.period {
            // Preserve the original cadence, skipping periods that elapsed
            // while servicing the callback instead of endlessly catching up.
            let elapsed = now.saturating_sub(self.due_time);
            let nanos = elapsed.as_nanos() % period.as_nanos();
            let remainder = Duration::new(
                (nanos / 1_000_000_000) as u64,
                (nanos % 1_000_000_000) as u32,
            );
            self.due_time = now.saturating_add(period - remainder);
        }
    }
}

impl OrderedTimeoutQueue {
    pub const fn new() -> Self {
        Self {
            inner: Vec::new(),
            process_deadline: None,
        }
    }

    pub fn push(&mut self, timeout: Timeout) {
        self.inner.push(timeout);

        // Note reverse compare order so that earliest expiring item is at end of vec. We do this so
        // that we can use Vec::pop below to retrieve the item that is next due.
        self.inner
            .sort_by_key(|timeout| core::cmp::Reverse(timeout.due_time));
    }

    pub fn peek_next_due_time(&self) -> Option<Duration> {
        let timeout = self.inner.last()?;

        Some(timeout.due_time)
    }

    pub fn pop(&mut self) -> Option<Timeout> {
        self.inner.pop()
    }

    /// Remove an expired process deadline, independently of callback ordering.
    fn take_expired_process_deadline(&mut self, now: u64) -> bool {
        if self
            .process_deadline
            .is_some_and(|deadline| deadline.wrapping_sub(now) as i64 <= 0)
        {
            self.process_deadline = None;
            true
        } else {
            false
        }
    }

    /// Program whichever kind of deadline comes first.
    fn rearm(&self) {
        let now = arch_time::counter();
        let callback_wait = self
            .peek_next_due_time()
            .and_then(arch_time::timeout_due_counter)
            .map(|deadline| deadline.saturating_sub(now).min(arch_time::MAX_TIMER_TICKS));
        let process_wait = self
            .process_deadline
            .map(|deadline| (deadline.wrapping_sub(now) as i64).max(0) as u64);
        let wait = callback_wait.into_iter().chain(process_wait).min();

        if let Some(wait) = wait {
            arch_time::set_timeout_irq(now.wrapping_add(wait));
        } else {
            arch_time::conclude_timeout_irq();
        }
    }
}

//--------------------------------------------------------------------------------------------------
// Public Code
//--------------------------------------------------------------------------------------------------

/// Return a reference to the global TimeManager.
pub fn time_manager() -> &'static TimeManager {
    &TIME_MANAGER
}

impl TimeManager {
    /// Compatibility string.
    pub const COMPATIBLE: &'static str = "ARM Architectural Timer";

    /// Create an instance.
    pub const fn new() -> Self {
        Self {
            queue: IRQSafeNullLock::new(OrderedTimeoutQueue::new()),
            #[cfg(feature = "test_build")]
            test_tick_limit: AtomicU64::new(arch_time::MAX_TIMER_TICKS),
            #[cfg(feature = "test_build")]
            test_expirations: AtomicU64::new(0),
        }
    }

    /// The timer's resolution.
    pub fn resolution(&self) -> Duration {
        arch_time::resolution()
    }

    /// The uptime since power-on of the device.
    ///
    /// This includes time consumed by firmware and bootloaders.
    pub fn uptime(&self) -> Duration {
        arch_time::uptime()
    }

    /// Spin for a given duration.
    pub fn spin_for(&self, duration: Duration) {
        arch_time::spin_for(duration)
    }

    /// Read the monotonic timer counter in ticks.
    pub fn counter(&self) -> u64 {
        arch_time::counter()
    }

    /// Return the architectural counter frequency in Hz.
    pub fn counter_frequency(&self) -> NonZeroU32 {
        arch_time::counter_frequency()
    }

    /// Return whole nanoseconds elapsed between counter samples.
    ///
    /// Initialize `remainder` to zero and preserve it across samples to
    /// carry fractional nanoseconds. Elapsed time saturates at u64::MAX.
    pub fn elapsed_nanos(&self, start: u64, end: u64, remainder: &mut u32) -> u64 {
        arithmetic::elapsed_nanos(end.wrapping_sub(start), self.counter_frequency(), remainder)
    }

    /// Schedule a bounded chunk of a sleeping process's delay.
    ///
    /// The scheduler must have local IRQs masked. It will be notified
    /// when the chunk expires and is responsible for checking elapsed
    /// time and scheduling additional chunks as needed.
    pub(crate) fn set_process_timeout(&self, delay_ns: u64) {
        assert!(exception::asynchronous::is_local_irq_masked());
        self.queue.lock(|queue| {
            let max_timer_ticks = arch_time::MAX_TIMER_TICKS;
            #[cfg(feature = "test_build")]
            let max_timer_ticks = max_timer_ticks.min(self.test_tick_limit.load(Ordering::Relaxed));

            let ticks =
                arithmetic::delay_ticks(delay_ns, self.counter_frequency(), max_timer_ticks);
            queue.process_deadline = Some(self.counter().wrapping_add(ticks));
            queue.rearm();
        });
    }

    /// Cancel the pending process timeout, leaving callbacks scheduled.
    pub(crate) fn cancel_process_timeout(&self) {
        assert!(exception::asynchronous::is_local_irq_masked());
        self.queue.lock(|queue| {
            queue.process_deadline = None;
            queue.rearm();
        });
    }

    /// Restrict process timer chunks in test builds, leaving callbacks unchanged.
    ///
    /// Pass u64::MAX to restore the architectural maximum.
    #[cfg(feature = "test_build")]
    pub fn test_set_process_tick_limit(&self, limit: u64) {
        assert!(limit > 0);
        self.test_tick_limit.store(limit, Ordering::Relaxed);
    }

    /// Count actual process deadline expirations in a test build.
    #[cfg(feature = "test_build")]
    pub fn test_process_expirations(&self) -> u64 {
        self.test_expirations.load(Ordering::Relaxed)
    }

    /// Simulate an early IRQ and verify that a future callback stays armed.
    ///
    /// The test must mask local IRQs, queue a future callback with adequate
    /// slack for executing the handler, and have no pending process timeout.
    #[cfg(feature = "test_build")]
    pub fn test_rearm_early_irq(&self) {
        use exception::asynchronous::interface::IRQHandler;

        assert!(exception::asynchronous::is_local_irq_masked());
        let expected = self.queue.lock(|queue| {
            assert!(queue.process_deadline.is_none());
            let due = queue.peek_next_due_time().expect("No callback queued");
            let counter = arch_time::timeout_due_counter(due).unwrap();
            let now = self.counter();
            assert!(counter > now && counter - now <= arch_time::MAX_TIMER_TICKS);
            counter
        });

        assert_eq!(arch_time::test_armed_counter(), Some(expected));
        self.handle().expect("Early timer IRQ handler failed");
        assert!(self.counter() < expected);
        assert_eq!(arch_time::test_armed_counter(), Some(expected));
    }

    /// Set a timeout.
    fn set_timeout(&self, timeout: Timeout) {
        self.queue.lock(|queue| {
            queue.push(timeout);

            queue.rearm();
        });
    }

    /// Set a one-shot timeout.
    pub fn set_timeout_once(&self, delay: Duration, callback: TimeoutCallback) {
        let timeout = Timeout {
            due_time: self.uptime() + delay,
            period: None,
            callback,
        };

        self.set_timeout(timeout);
    }

    /// Set a periodic timeout.
    pub fn set_timeout_periodic(&self, delay: Duration, callback: TimeoutCallback) {
        assert!(!delay.is_zero(), "Periodic callback needs a nonzero period");
        let timeout = Timeout {
            due_time: self.uptime() + delay,
            period: Some(delay),
            callback,
        };

        self.set_timeout(timeout);
    }
}

impl Default for TimeManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Initialize the timer subsystem.
pub fn init() -> Result<(), &'static str> {
    static INIT_DONE: AtomicBool = AtomicBool::new(false);
    if INIT_DONE.load(Ordering::Relaxed) {
        return Err("Init already done");
    }

    let timer_descriptor =
        driver::DeviceDriverDescriptor::new(time_manager(), None, Some(arch_time::timeout_irq()));
    driver::driver_manager().register_driver(timer_descriptor);

    INIT_DONE.store(true, Ordering::Relaxed);
    Ok(())
}

//------------------------------------------------------------------------------
// OS Interface Code
//------------------------------------------------------------------------------

impl driver::interface::DeviceDriver for TimeManager {
    type IRQNumberType = IRQNumber;

    fn compatible(&self) -> &'static str {
        Self::COMPATIBLE
    }

    fn register_and_enable_irq_handler(
        &'static self,
        irq_number: &Self::IRQNumberType,
    ) -> Result<(), &'static str> {
        use exception::asynchronous::{IRQHandlerDescriptor, irq_manager};

        let descriptor = IRQHandlerDescriptor::new(*irq_number, Self::COMPATIBLE, self);

        irq_manager().register_handler(descriptor)?;
        irq_manager().enable(irq_number);

        Ok(())
    }
}

impl exception::asynchronous::interface::IRQHandler for TimeManager {
    fn handle(&self) -> Result<(), &'static str> {
        arch_time::conclude_timeout_irq();

        let (process_expired, maybe_timeout) = self.queue.lock(|queue| {
            let process_expired = queue.take_expired_process_deadline(self.counter());
            let timeout = queue
                .peek_next_due_time()
                .filter(|due_time| *due_time <= self.uptime())
                .and_then(|_| queue.pop());
            (process_expired, timeout)
        });

        // A process timeout must be noticed even if periodic callbacks
        // are overdue. The scheduler and callbacks must run unlocked.
        if process_expired {
            #[cfg(feature = "test_build")]
            self.test_expirations.fetch_add(1, Ordering::Relaxed);
            crate::scheduler::timer_expired();
        }

        // Handle at most one callback per interrupt; an overdue queue
        // must not trap the CPU in an unbounded loop in the IRQ handler.
        if let Some(mut timeout) = maybe_timeout {
            (timeout.callback)();

            if timeout.is_periodic() {
                timeout.refresh(self.uptime());
                self.queue.lock(|queue| queue.push(timeout));
            }
        }

        // An early or stale IRQ still needs to re-arm the next deadline.
        self.queue.lock(|queue| queue.rearm());

        Ok(())
    }
}
