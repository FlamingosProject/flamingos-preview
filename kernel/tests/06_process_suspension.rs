//! Exercise real SVC suspension, kernel idle, timer IRQ, and process restoration.

#![no_main]
#![no_std]

extern crate alloc;

use aarch64_cpu::registers::{DAIF, TTBR0_EL1};
use alloc::boxed::Box;
use core::{
    arch::{asm, global_asm},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use libkernel::{bsp, cpu, driver, exception, info, memory, process, state, time};
use tock_registers::interfaces::Readable;

static CALLBACKS: AtomicUsize = AtomicUsize::new(0);

// Safety: this private fixture is called with the AAPCS64 ABI, saves all
// callee-saved registers, and returns through its original link register.
// It uses the process's aligned backed stack; SVC preserves all but x0.
// Need: Rust cannot keep known values in every register across a real SVC.
global_asm!(
    r#"
    .section .text.suspension_fixture, "ax"
    .global suspension_register_fixture
    .type suspension_register_fixture, %function
suspension_register_fixture:
    sub sp, sp, #112
    stp x19, x20, [sp, #0]
    stp x21, x22, [sp, #16]
    stp x23, x24, [sp, #32]
    stp x25, x26, [sp, #48]
    stp x27, x28, [sp, #64]
    stp x29, x30, [sp, #80]
    mov x1, #1
    mov x2, #2
    mov x3, #3
    mov x4, #4
    mov x5, #5
    mov x6, #6
    mov x7, #7
    mov x8, #8
    mov x9, #9
    mov x10, #10
    mov x11, #11
    mov x12, #12
    mov x13, #13
    mov x14, #14
    mov x15, #15
    mov x16, #16
    mov x17, #17
    mov x18, #18
    mov x19, #19
    mov x20, #20
    mov x21, #21
    mov x22, #22
    mov x23, #23
    mov x24, #24
    mov x25, #25
    mov x26, #26
    mov x27, #27
    mov x28, #28
    mov x29, #29
    mov x30, #30
    cmp x1, x1
    svc #2
    str x0, [sp, #96]
    mrs x0, nzcv
    eor x0, x0, #0x60000000
    cbnz x0, 2f
    .irp reg,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30
        cmp x\reg, #\reg
        b.ne 2f
    .endr
    ldr x0, [sp, #96]
    b 3f
2:  mov x0, #-1
3:  ldp x19, x20, [sp, #0]
    ldp x21, x22, [sp, #16]
    ldp x23, x24, [sp, #32]
    ldp x25, x26, [sp, #48]
    ldp x27, x28, [sp, #64]
    ldp x29, x30, [sp, #80]
    add sp, sp, #112
    ret
    .size suspension_register_fixture, . - suspension_register_fixture
    .text
"#
);

// Safety: the assembly definition follows AAPCS64 and accesses only the
// current backed stack plus the installed scalar syscall ABI.
// Need: refer to the private assembly fixture from the Rust test.
unsafe extern "C" {
    /// Suspend while keeping known register values across the SVC.
    ///
    /// # Safety
    ///
    /// Requires a managed process stack and initialized SVC/timer handlers.
    ///
    /// # Need
    ///
    /// The implementation is assembly so Rust cannot reassign test registers.
    fn suspension_register_fixture(nanoseconds: u64) -> u64;
}

/// Initialize normal IRQ routing, then enter the private process fixture.
///
/// # Safety
///
/// Boot has installed the high mappings and parked every other core. This
/// unique entry is called once, on the high boot stack, with events masked.
///
/// # Need
///
/// Hardware initialization and the first process transfer require EL1 setup.
// Safety: this executable defines the unique kernel entry expected by boot.
// Need: boot assembly locates it by its unmangled name.
#[unsafe(no_mangle)]
unsafe fn kernel_init() -> ! {
    // Safety: the boot contract gives exclusive early access to vector and
    // driver initialization. The driver manager finishes before process entry.
    // Need: establish real timer IRQ delivery for the suspension fixture.
    unsafe {
        exception::handling_init();
        memory::init();
        time::init().unwrap();
        bsp::driver::init().unwrap();
        driver::driver_manager().init_drivers_and_irqs();
    }
    state::state_manager().transition_to_single_core_main();

    time::time_manager().set_timeout_once(Duration::from_secs(1), Box::new(|| {}));
    time::time_manager().test_rearm_early_irq();
    let frequency = u64::from(time::time_manager().counter_frequency().get());
    time::time_manager().test_set_process_tick_limit((frequency / 1000).max(1));

    // An ordinary timeout must run while the process is parked, on the high
    // idle stack, and must be allowed to enqueue another callback unlocked.
    time::time_manager().set_timeout_once(
        Duration::from_millis(2),
        Box::new(|| {
            let sp: usize;
            // Safety: reading SP does not modify stack contents or processor state.
            // Need: prove IRQ callbacks execute on idle's high stack while blocked.
            unsafe { asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags)) };
            assert!(sp >= 0xffff_ffff_c000_0000);
            CALLBACKS.fetch_add(1, Ordering::Relaxed);
            time::time_manager().set_timeout_once(
                Duration::from_millis(1),
                Box::new(|| {
                    CALLBACKS.fetch_add(1, Ordering::Relaxed);
                }),
            );
        }),
    );
    // Safety: the fixture is trusted nonreturning code, all required drivers
    // are initialized, and other cores remain parked throughout the test.
    // Need: use the real low stack and scheduled process ownership path.
    unsafe { process::test_run_process(process_fixture) }
}

fn process_fixture() -> ! {
    let timer = time::time_manager();
    let masks = DAIF.get();
    let root = TTBR0_EL1.get();
    let expirations = timer.test_process_expirations();
    let canary = core::hint::black_box([0x0123_4567_89ab_cdef_u64; 32]);
    assert_eq!(flamingos_syscall::delay(0), 0);
    assert_eq!(DAIF.get(), masks);

    for requested in [1, 17, 1_000_000, 20_000_000, 1_000_000, 1] {
        let start = timer.counter();
        // Safety: the fixture follows AAPCS64 and invokes the registered SVC
        // handler on this live process's backed, aligned stack.
        // Need: verify x1-x30, flags, stack, and return address across suspension.
        let excess = unsafe { suspension_register_fixture(requested) };
        let end = timer.counter();
        assert_ne!(excess, u64::MAX, "Register or flags were not restored");
        let elapsed = timer.elapsed_nanos(start, end, &mut 0);
        assert!(elapsed >= requested, "delay returned early");
        assert!(
            excess <= elapsed - requested,
            "Reported excess exceeds observed time"
        );
        assert_eq!(DAIF.get(), masks);
        assert_eq!(TTBR0_EL1.get(), root);
        assert_eq!(
            *core::hint::black_box(&canary),
            [0x0123_4567_89ab_cdef_u64; 32]
        );
        info!("delay({}) resumed; excess {} ns", requested, excess);
    }
    assert_eq!(CALLBACKS.load(Ordering::Relaxed), 2);
    assert!(timer.test_process_expirations() - expirations >= 10);
    timer.test_set_process_tick_limit(u64::MAX);
    info!("Process suspension and timer callback checks passed");
    cpu::qemu_exit_success()
}
