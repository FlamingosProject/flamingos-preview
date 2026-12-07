//! Dispatch the scalar syscall ABI used by privileged init.

use crate::{bsp, exception::ExceptionContext, scheduler, time::time_manager};
use flamingos_syscall::{
    INVALID_ARGUMENT, NO_DEVICE, NOT_IMPLEMENTED, SUCCESS, SYS_DELAY, SYS_SET_LED,
};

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
    argument: u64,
    frame: *mut ExceptionContext,
) -> *mut ExceptionContext {
    let start = time_manager().counter();
    let result = if number == SYS_DELAY {
        if argument != 0 {
            // Safety: the exception handler transfers its exclusive live frame;
            // the scheduler validates the managed stack and retains its backing.
            // Need: suspend execution and return using the kernel idle stack.
            return unsafe { scheduler::block(frame, argument, start) };
        }
        0
    } else {
        dispatch(number, argument) as u64
    };
    // Safety: this syscall did not park the frame; it is still exclusive/live.
    // Need: supply the scalar result to the assembly restoration sequence.
    unsafe { (*frame).set_result(result) };
    frame
}

/// Validate a syscall before touching its kernel-owned device.
pub(crate) fn dispatch(number: u16, argument: u64) -> i64 {
    match number {
        SYS_SET_LED => {
            let on = match argument {
                0 => false,
                1 => true,
                _ => return INVALID_ARGUMENT,
            };
            match bsp::driver::set_activity_led(on) {
                Ok(()) => SUCCESS,
                Err(_) => NO_DEVICE,
            }
        }
        _ => NOT_IMPLEMENTED,
    }
}
