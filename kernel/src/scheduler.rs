//! Cooperative suspension of the boot core's single privileged process.
//!
//! The active mapping owner moves between running, blocked, and ready slots.
//! A blocked frame stays on its backed process stack; IRQ return restores it
//! only after all Rust handlers and interrupt-controller completion finish.

use crate::{
    bsp, cpu,
    exception::{ExceptionContext, asynchronous},
    memory::Address,
    process::{ADDRESS_END, ActiveProcess, MemoryAccess, ProcessIdentity},
    time::time_manager,
};
use alloc::{boxed::Box, vec, vec::Vec};
use core::{
    cell::UnsafeCell,
    mem::size_of,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering, compiler_fence},
};
use libmingo::ErrorInfo;
use program_image::pages::PAGE_SIZE;

const IDLE_STACK_WORDS: usize = 4096;

/// Raw ownership avoids borrowing a live stack through a Rust slice or Box.
struct IdleStack {
    backing: NonNull<[u128]>,
}

impl IdleStack {
    fn new() -> Self {
        let backing = vec![0_u128; IDLE_STACK_WORDS].into_boxed_slice();
        Self {
            backing: NonNull::new(Box::into_raw(backing)).unwrap(),
        }
    }

    /// Create a fresh idle frame, abandoning any earlier idle continuation.
    ///
    /// # Safety
    ///
    /// Execution must be on the process stack with IRQs masked. No live idle
    /// frames or Rust borrows into the idle allocation may be in use.
    ///
    /// # Need
    ///
    /// The exception epilogue needs a frame at the top of a different stack.
    unsafe fn fresh_frame(&mut self) -> *mut ExceptionContext {
        // Safety: the raw-owned allocation has IDLE_STACK_WORDS aligned u128s.
        // The frame is 272 bytes, a multiple of 16, and fits below the top.
        // Caller guarantees the old stack contents are no longer live.
        // Need: initialize the exact bytes consumed by exception assembly.
        unsafe {
            let top = self.backing.as_ptr().cast::<u128>().add(IDLE_STACK_WORDS);
            let frame = top.cast::<ExceptionContext>().sub(1);
            frame.write(ExceptionContext::idle(idle as *const () as u64));
            frame
        }
    }
}

impl Drop for IdleStack {
    fn drop(&mut self) {
        // Safety: this private owner is only destroyed before installation;
        // the installed scheduler lives permanently and is never taken out.
        // Thus no executing stack or saved frame refers to this allocation.
        // Need: reconstruct the allocation owner created by Box::into_raw.
        unsafe { drop(Box::from_raw(self.backing.as_ptr())) }
    }
}

/// Remaining duration and a counter sample, without an overflowing deadline.
struct Delay {
    remaining_ns: u64,
    excess_ns: u64,
    sampled_at: u64,
    fraction: u32,
}

impl Delay {
    fn new(nanoseconds: u64, start: u64) -> Self {
        Self {
            remaining_ns: nanoseconds,
            excess_ns: 0,
            sampled_at: start,
            fraction: 0,
        }
    }

    /// Account whole elapsed nanoseconds, carrying the fractional remainder.
    fn sample(&mut self) {
        let timer = time_manager();
        let now = timer.counter();
        let elapsed = timer.elapsed_nanos(self.sampled_at, now, &mut self.fraction);
        self.sampled_at = now;
        if elapsed >= self.remaining_ns {
            self.excess_ns = self.excess_ns.saturating_add(elapsed - self.remaining_ns);
            self.remaining_ns = 0;
        } else {
            self.remaining_ns -= elapsed;
        }
    }
}

/// A parked process and the exclusive frame token awaiting restoration.
struct SuspendedProcess {
    process: ActiveProcess,
    frame: NonNull<ExceptionContext>,
    delay: Delay,
}

/// One owning slot per state; only one process is admitted in this chapter.
struct ProcessTable {
    running: Option<ActiveProcess>,
    blocked: Option<SuspendedProcess>,
    ready: Option<SuspendedProcess>,
    timeout_expired: bool,
    idle_stack: IdleStack,
}

impl ProcessTable {
    fn new(process: ActiveProcess) -> Self {
        Self {
            running: Some(process),
            blocked: None,
            ready: None,
            timeout_expired: false,
            idle_stack: IdleStack::new(),
        }
    }
}

/// Access is private, boot-core-only, non-reentrant, and IRQ-masked.
struct BootCoreScheduler {
    table: UnsafeCell<Option<ProcessTable>>,
    borrowed: AtomicBool,
}

// Safety: with_table checks boot-core affinity and IRQ masking before access,
// and rejects recursion before creating a reference. Other cores cannot access
// the cell. No reference escapes the closure, and ActiveProcess stays !Send.
// Need: global exception entry must reach the same core-bound owning table.
unsafe impl Sync for BootCoreScheduler {}

static SCHEDULER: BootCoreScheduler = BootCoreScheduler {
    table: UnsafeCell::new(None),
    borrowed: AtomicBool::new(false),
};

impl BootCoreScheduler {
    fn with_table<R>(&self, f: impl FnOnce(&mut Option<ProcessTable>) -> R) -> R {
        assert_eq!(cpu::smp::core_id::<u64>(), bsp::cpu::BOOT_CORE_ID);
        assert!(asynchronous::is_local_irq_masked());
        compiler_fence(Ordering::SeqCst);
        assert!(
            !self.borrowed.swap(true, Ordering::Acquire),
            "Scheduler reentry"
        );
        struct BorrowGuard<'a>(&'a AtomicBool);
        impl Drop for BorrowGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let guard = BorrowGuard(&self.borrowed);
        // Safety: affinity, masking, and the guard establish exclusive access.
        // The closure cannot return a reference tied to this temporary borrow.
        // Need: exception entry shares a core-local table containing !Send owners.
        let result = f(unsafe { &mut *self.table.get() });
        drop(guard);
        result
    }
}

/// Transfer the active mapping owner, leaving IRQs masked for process launch.
pub(crate) fn install(process: ActiveProcess) {
    asynchronous::local_irq_mask();
    compiler_fence(Ordering::SeqCst);
    SCHEDULER.with_table(|table| {
        assert!(table.is_none(), "A process is already installed");
        *table = Some(ProcessTable::new(process));
    });
}

/// Copy a nonempty message and the running process's kernel-owned identity.
///
/// No reference to the live stack or scheduler state escapes this call.
///
/// Validate every touched page against both the owned descriptors and the active
/// hardware translation before reading. The single-core scheduler keeps the
/// mapping owner alive and IRQs masked until the copy has finished.
pub(crate) fn copy_user_message(
    address: u64,
    length: u64,
) -> Result<(ProcessIdentity, Vec<u8>), ErrorInfo> {
    let end = address
        .checked_add(length)
        .filter(|&end| end <= ADDRESS_END)
        .ok_or(ErrorInfo::InvalidAddress(address))?;
    SCHEDULER.with_table(|table| {
        let process = table
            .as_ref()
            .and_then(|table| table.running.as_ref())
            .ok_or(ErrorInfo::InvalidAddress(address))?;
        let memory = process.process().memory();
        let mut cursor = address;
        while cursor < end {
            let virtual_address = Address::new(cursor as usize);
            let expected = memory
                .translate(virtual_address)
                .map_err(|_| ErrorInfo::InvalidAddress(cursor))?;
            let actual = process
                .translate_hardware(virtual_address, MemoryAccess::Read)
                .map_err(|_| ErrorInfo::InvalidAddress(cursor))?;
            if actual != expected {
                return Err(ErrorInfo::InvalidAddress(cursor));
            }
            cursor = (cursor / PAGE_SIZE as u64 + 1) * PAGE_SIZE as u64;
        }

        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length as usize)
            .map_err(|_| ErrorInfo::OutOfMemory)?;
        for cursor in address..end {
            let byte: u32;
            // Safety: every touched page is readable, backed by the retained
            // process, and still mapped. IRQs are masked and no other core
            // executes; the address is in the lower process range.
            // Need: load machine bytes without creating Rust references to
            // process memory (which can include the live stack).
            unsafe {
                core::arch::asm!(
                    "ldrb {byte:w}, [{address}]",
                    byte = out(reg) byte,
                    address = in(reg) cursor,
                    options(readonly, nostack, preserves_flags),
                );
            }
            bytes.push(byte as u8);
        }
        Ok((process.process().identity(), bytes))
    })
}

/// Park a live SVC frame and select the idle stack for exception return.
///
/// # Safety
///
/// `frame` must be this core's exclusive live SVC frame, on the installed
/// process's stack. No Rust reference to it may survive exception return.
/// IRQs must be masked and all other cores must remain parked.
///
/// # Need
///
/// The frame remains on a suspended stack until assembly restores it later.
pub(crate) unsafe fn block(
    frame: *mut ExceptionContext,
    nanoseconds: u64,
    start: u64,
) -> *mut ExceptionContext {
    SCHEDULER.with_table(|table| {
        let table = table.as_mut().expect("delay requires a managed process");
        let process = table.running.take().expect("No running process to block");
        let memory = process.process().memory();
        let address = frame as usize as u64;
        assert_eq!(address % 16, 0);
        assert!(address >= memory.stack_start());
        assert!(address <= memory.stack_top() - size_of::<ExceptionContext>() as u64);
        assert!(table.blocked.is_none() && table.ready.is_none());
        let mut delay = Delay::new(nanoseconds, start);
        delay.sample();
        let remaining = delay.remaining_ns;
        table.blocked = Some(SuspendedProcess {
            process,
            frame: NonNull::new(frame).unwrap(),
            delay,
        });
        table.timeout_expired = false;
        time_manager().set_process_timeout(remaining);
        // Safety: range checks establish that entry came from the low process
        // stack, so no idle continuation or borrow is live. IRQs remain masked.
        // Need: choose a fresh high-stack idle continuation for the epilogue.
        unsafe { table.idle_stack.fresh_frame() }
    })
}

/// Notify the scheduler outside the timer lock; switching waits for IRQ return.
pub(crate) fn timer_expired() {
    SCHEDULER.with_table(|table| {
        if let Some(table) = table {
            table.timeout_expired = true;
        }
    });
}

/// Select a ready process only after all interrupt dispatch has completed.
///
/// # Safety
///
/// `interrupted` must be the exclusive live IRQ frame. All driver locks and
/// interrupt-controller acknowledgements must be complete, IRQs still masked,
/// and no Rust frame references may survive the ensuing assembly stack switch.
///
/// # Need
///
/// Exception return must restore a parked process stack rather than idle's.
pub(crate) unsafe fn on_irq_return(interrupted: *mut ExceptionContext) -> *mut ExceptionContext {
    SCHEDULER.with_table(|table| {
        let Some(table) = table else {
            return interrupted;
        };
        if !table.timeout_expired {
            return interrupted;
        }
        table.timeout_expired = false;
        let Some(blocked) = table.blocked.as_mut() else {
            return interrupted;
        };
        blocked.delay.sample();
        if blocked.delay.remaining_ns != 0 {
            time_manager().set_process_timeout(blocked.delay.remaining_ns);
            return interrupted;
        }

        table.ready = table.blocked.take();
        time_manager().cancel_process_timeout();
        let mut ready = table.ready.take().unwrap();
        // Include time spent handling other interrupts and selecting the process.
        ready.delay.sample();
        // Safety: the blocked record retained the stack owner and exclusive
        // frame token. The old SVC Rust handler returned before idle started.
        // Need: write the raw excess-nanoseconds result into the saved x0.
        unsafe { ready.frame.as_mut().set_result(ready.delay.excess_ns) };
        let frame = ready.frame.as_ptr();
        table.running = Some(ready.process);
        frame
    })
}

/// Idle uses its own stack, with IRQs enabled by exception return.
fn idle() -> ! {
    loop {
        aarch64_cpu::asm::wfi();
    }
}
