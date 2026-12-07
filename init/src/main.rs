#![no_std]
#![no_main]

const LED_HALF_PERIOD_NS: u64 = 1_000_000_000;

/// Blink the activity LED forever through the kernel's syscall ABI.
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
        libmingo::set_led(true).unwrap();
        libmingo::console_write("LED on\n").unwrap();
        libmingo::delay(LED_HALF_PERIOD_NS);
        libmingo::set_led(false).unwrap();
        libmingo::console_write("LED off\n").unwrap();
        libmingo::delay(LED_HALF_PERIOD_NS);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
