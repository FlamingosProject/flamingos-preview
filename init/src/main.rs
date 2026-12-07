#![no_std]
#![no_main]

/// Blink the activity LED forever through the kernel's scalar syscall ABI.
///
/// # Safety
///
/// The caller must enter at EL1h with asynchronous exceptions masked,
/// a mapped 16-byte-aligned process stack. The kernel must have installed
/// its SVC handler, registered this process, and enabled its timer driver.
///
/// # Need
///
/// This entry point receives execution context from the kernel, which
/// Rust cannot validate.
// Safety: The kernel loads this unique entry symbol using its C ABI.
// Need: The loader must be able to locate the unmangled entry point.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _start() -> ! {
    loop {
        if flamingos_syscall::set_led(true) != flamingos_syscall::SUCCESS {
            panic!("LED on syscall failed");
        }
        flamingos_syscall::delay(250_000_000);
        if flamingos_syscall::set_led(false) != flamingos_syscall::SUCCESS {
            panic!("LED off syscall failed");
        }
        flamingos_syscall::delay(250_000_000);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
