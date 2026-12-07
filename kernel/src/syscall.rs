//! Dispatch the syscall ABI used by privileged init.

use crate::{bsp, console, exception::ExceptionContext, scheduler, time::time_manager};
use libmingo::{ErrorInfo, FAILURE, SUCCESS, SYS_CONSOLE_WRITE, SYS_DELAY, SYS_SET_LED};

/// Dispatch an operation and choose its immediate or suspended return frame.
///
/// # Safety
///
/// `frame` must be this core's exclusive live SVC frame with IRQs masked.
/// A nonzero delay requires an installed, trusted process on its backed stack.
/// No reference to the frame may survive a later assembly stack switch.
///
/// # Need
///
/// Blocking retains the raw frame for a later exception-return restoration.
pub(crate) unsafe fn dispatch_frame(
    number: u16,
    arguments: [u64; 2],
    frame: *mut ExceptionContext,
) -> *mut ExceptionContext {
    let start = time_manager().counter();
    if number == SYS_DELAY {
        if arguments[0] != 0 {
            // Safety: the exception handler transfers its exclusive live frame;
            // the scheduler validates the managed stack and retains its backing.
            // Need: suspend execution and return using the kernel idle stack.
            return unsafe { scheduler::block(frame, arguments[0], start) };
        }
        // Safety: the zero delay did not park the exclusive live frame.
        // Need: supply the raw x0 result to the assembly restoration sequence.
        unsafe { (*frame).set_result(0) };
    } else {
        let result = match dispatch(number, arguments) {
            Ok(()) => [SUCCESS, 0, 0],
            Err(error) => {
                let [code, data] = error.registers();
                [FAILURE, code, data]
            }
        };
        // Safety: fallible syscalls do not park the exclusive live frame.
        // Need: supply the status and payload to exception restoration.
        unsafe { (*frame).set_fallible_result(result) };
    }
    frame
}

/// Validate a syscall before touching its kernel-owned device.
fn dispatch(number: u16, [argument, length]: [u64; 2]) -> Result<(), ErrorInfo> {
    match number {
        SYS_SET_LED => {
            let on = match argument {
                0 => false,
                1 => true,
                _ => return Err(ErrorInfo::InvalidArgument),
            };
            bsp::driver::set_activity_led(on).map_err(|_| ErrorInfo::NoDevice)
        }
        SYS_CONSOLE_WRITE => {
            if length == 0 {
                return Ok(());
            }
            let (identity, bytes) = scheduler::copy_user_message(argument, length)?;
            let text = core::str::from_utf8(&bytes).map_err(|_| ErrorInfo::InvalidUtf8)?;
            let timestamp = time_manager().uptime();
            console::console()
                .write_fmt(format_args!(
                    "[  {:>3}.{:06}] {}({}): {}",
                    timestamp.as_secs(),
                    timestamp.subsec_micros(),
                    identity.name,
                    identity.id,
                    text,
                ))
                .expect("Terminal console write failed");
            Ok(())
        }
        _ => Err(ErrorInfo::NotImplemented),
    }
}
