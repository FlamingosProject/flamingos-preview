// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Copyright (c) 2018-2023 Andre Richter <andre.o.richter@gmail.com>

//! Architectural synchronous and asynchronous exception handling.
//!
//! # Orientation
//!
//! Since arch modules are imported into generic modules using the path attribute, the path of this
//! file is:
//!
//! crate::exception::arch_exception

use crate::{exception, memory, symbols};
use aarch64_cpu::{asm::barrier, registers::*};
use core::{arch::global_asm, cell::UnsafeCell, fmt};
use tock_registers::{
    interfaces::{Readable, Writeable},
    registers::InMemoryRegister,
};

// Assembly counterpart to this file.
global_asm!(include_str!("exception.s"));

//--------------------------------------------------------------------------------------------------
// Private Definitions
//--------------------------------------------------------------------------------------------------

/// Wrapper structs for memory copies of registers.
#[repr(transparent)]
struct SpsrEL1(InMemoryRegister<u64, SPSR_EL1::Register>);
#[repr(transparent)]
struct EsrEL1(InMemoryRegister<u64, ESR_EL1::Register>);

/// The exception context as it is stored on the stack on exception entry.
#[repr(C, align(16))]
pub(crate) struct ExceptionContext {
    /// General Purpose Registers.
    gpr: [u64; 30],

    /// The link register, aka x30.
    lr: u64,

    /// Exception link register. The program counter at the time the exception happened.
    elr_el1: u64,

    /// Saved program status.
    spsr_el1: SpsrEL1,

    /// Exception syndrome register.
    esr_el1: EsrEL1,
}

const _: () = {
    assert!(core::mem::size_of::<ExceptionContext>() == 272);
    assert!(core::mem::align_of::<ExceptionContext>() == 16);
    assert!(core::mem::offset_of!(ExceptionContext, lr) == 240);
    assert!(core::mem::offset_of!(ExceptionContext, elr_el1) == 248);
    assert!(core::mem::offset_of!(ExceptionContext, spsr_el1) == 256);
    assert!(core::mem::offset_of!(ExceptionContext, esr_el1) == 264);
};

impl ExceptionContext {
    /// Build an idle return frame: EL1h, IRQ enabled, other events masked.
    pub(crate) fn idle(entry: u64) -> Self {
        Self {
            gpr: [0; 30],
            lr: 0,
            elr_el1: entry,
            spsr_el1: SpsrEL1(InMemoryRegister::new(0x345)),
            esr_el1: EsrEL1(InMemoryRegister::new(0)),
        }
    }

    /// Set the status and payload registers for a fallible syscall.
    pub(crate) fn set_fallible_result(&mut self, result: [u64; 3]) {
        self.gpr[..3].copy_from_slice(&result);
    }

    /// Set the raw x0 result restored on exception return.
    pub(crate) fn set_result(&mut self, result: u64) {
        self.gpr[0] = result;
    }
}

//--------------------------------------------------------------------------------------------------
// Private Code
//--------------------------------------------------------------------------------------------------

/// Prints verbose information about the exception and then panics.
fn default_exception_handler(exc: &ExceptionContext) {
    panic!(
        "CPU Exception!\n\n\
        {}",
        exc
    );
}

//------------------------------------------------------------------------------
// Current, EL0
//------------------------------------------------------------------------------

#[unsafe(no_mangle)]
extern "C" fn current_el0_synchronous(_e: &mut ExceptionContext) {
    panic!("Should not be here. Use of SP_EL0 in EL1 is not supported.")
}

#[unsafe(no_mangle)]
extern "C" fn current_el0_irq(_e: &mut ExceptionContext) {
    panic!("Should not be here. Use of SP_EL0 in EL1 is not supported.")
}

#[unsafe(no_mangle)]
extern "C" fn current_el0_serror(_e: &mut ExceptionContext) {
    panic!("Should not be here. Use of SP_EL0 in EL1 is not supported.")
}

//------------------------------------------------------------------------------
// Current, ELx
//------------------------------------------------------------------------------

/// Dispatch SVC and select the frame restored after this handler returns.
///
/// # Safety
///
/// `frame` must be the exclusive, aligned live frame saved by the vector.
/// Its stack must remain backed until the frame is eventually restored.
///
/// # Need
///
/// A raw frame token can be parked without retaining a Rust borrow across
/// a stack switch. The assembly caller restores the selected stack.
// Safety: this unique symbol is called only by the exception vector.
// Need: the vector references the handler by its unmangled name.
#[unsafe(no_mangle)]
unsafe extern "C" fn current_elx_synchronous(
    frame: *mut ExceptionContext,
) -> *mut ExceptionContext {
    // Safety: the vector supplied a valid exclusive frame; this borrow ends
    // before dispatch can park it or select a different stack.
    // Need: inspect registers written by the assembly entry sequence.
    let e = unsafe { &*frame };
    if let Some(ESR_EL1::EC::Value::SVC64) = e.esr_el1.exception_class() {
        let number = e.esr_el1.svc_number();
        let arguments = [e.gpr[0], e.gpr[1]];
        // Safety: the live frame is owned by this exception and no borrow
        // is used after dispatch. Dispatch retains backing if it suspends.
        // Need: a blocking syscall may select the kernel idle frame.
        return unsafe { crate::syscall::dispatch_frame(number, arguments, frame) };
    }

    default_exception_handler(e);
    unreachable!()
}

/// Service every pending interrupt before selecting an exception return frame.
///
/// # Safety
///
/// `frame` must be the exclusive live frame saved by this core's IRQ vector.
///
/// # Need
///
/// Selecting a suspended process frame changes SP after Rust returns.
// Safety: this unique symbol is called only by the exception vector.
// Need: the vector references the handler by its unmangled name.
#[unsafe(no_mangle)]
unsafe extern "C" fn current_elx_irq(frame: *mut ExceptionContext) -> *mut ExceptionContext {
    // Safety: the vector masked IRQs and this token stays in this handler.
    // Need: the IRQ manager requires proof of architectural IRQ entry.
    let token = unsafe { &exception::asynchronous::IRQContext::new() };
    exception::asynchronous::irq_manager().handle_pending_irqs(token);
    // Safety: all driver locks and interrupt-controller completion have
    // finished; the scheduler owns every frame it may return instead.
    // Need: resume a process only at the final IRQ return boundary.
    unsafe { crate::scheduler::on_irq_return(frame) }
}

#[unsafe(no_mangle)]
extern "C" fn current_elx_serror(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

//------------------------------------------------------------------------------
// Lower, AArch64
//------------------------------------------------------------------------------

#[unsafe(no_mangle)]
extern "C" fn lower_aarch64_synchronous(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

#[unsafe(no_mangle)]
extern "C" fn lower_aarch64_irq(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

#[unsafe(no_mangle)]
extern "C" fn lower_aarch64_serror(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

//------------------------------------------------------------------------------
// Lower, AArch32
//------------------------------------------------------------------------------

#[unsafe(no_mangle)]
extern "C" fn lower_aarch32_synchronous(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

#[unsafe(no_mangle)]
extern "C" fn lower_aarch32_irq(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

#[unsafe(no_mangle)]
extern "C" fn lower_aarch32_serror(e: &mut ExceptionContext) {
    default_exception_handler(e);
}

//------------------------------------------------------------------------------
// Misc
//------------------------------------------------------------------------------

/// Human readable SPSR_EL1.
#[rustfmt::skip]
impl fmt::Display for SpsrEL1 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // Raw value.
        writeln!(f, "SPSR_EL1: {:#010x}", self.0.get())?;

        let to_flag_str = |x| -> _ {
            if x { "Set" } else { "Not set" }
         };

        writeln!(f, "      Flags:")?;
        writeln!(f, "            Negative (N): {}", to_flag_str(self.0.is_set(SPSR_EL1::N)))?;
        writeln!(f, "            Zero     (Z): {}", to_flag_str(self.0.is_set(SPSR_EL1::Z)))?;
        writeln!(f, "            Carry    (C): {}", to_flag_str(self.0.is_set(SPSR_EL1::C)))?;
        writeln!(f, "            Overflow (V): {}", to_flag_str(self.0.is_set(SPSR_EL1::V)))?;

        let to_mask_str = |x| -> _ {
            if x { "Masked" } else { "Unmasked" }
        };

        writeln!(f, "      Exception handling state:")?;
        writeln!(f, "            Debug  (D): {}", to_mask_str(self.0.is_set(SPSR_EL1::D)))?;
        writeln!(f, "            SError (A): {}", to_mask_str(self.0.is_set(SPSR_EL1::A)))?;
        writeln!(f, "            IRQ    (I): {}", to_mask_str(self.0.is_set(SPSR_EL1::I)))?;
        writeln!(f, "            FIQ    (F): {}", to_mask_str(self.0.is_set(SPSR_EL1::F)))?;

        write!(f, "      Illegal Execution State (IL): {}",
            to_flag_str(self.0.is_set(SPSR_EL1::IL))
        )
    }
}

impl EsrEL1 {
    #[inline(always)]
    fn exception_class(&self) -> Option<ESR_EL1::EC::Value> {
        self.0.read_as_enum(ESR_EL1::EC)
    }

    /// Extract the 16-bit immediate after recognizing an AArch64 SVC.
    #[inline(always)]
    fn svc_number(&self) -> u16 {
        self.0.read(ESR_EL1::ISS) as u16
    }
}

/// Human readable ESR_EL1.
#[rustfmt::skip]
impl fmt::Display for EsrEL1 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // Raw print of whole register.
        writeln!(f, "ESR_EL1: {:#010x}", self.0.get())?;

        // Raw print of exception class.
        write!(f, "      Exception Class         (EC) : {:#x}", self.0.read(ESR_EL1::EC))?;

        // Exception class.
        let ec_translation = match self.exception_class() {
            Some(ESR_EL1::EC::Value::DataAbortCurrentEL) => "Data Abort, current EL",
            _ => "N/A",
        };
        writeln!(f, " - {}", ec_translation)?;

        // Raw print of instruction specific syndrome.
        write!(f, "      Instr Specific Syndrome (ISS): {:#x}", self.0.read(ESR_EL1::ISS))
    }
}

impl ExceptionContext {
    #[inline(always)]
    fn exception_class(&self) -> Option<ESR_EL1::EC::Value> {
        self.esr_el1.exception_class()
    }

    #[inline(always)]
    fn fault_address_valid(&self) -> bool {
        use ESR_EL1::EC::Value::*;

        match self.exception_class() {
            None => false,
            Some(ec) => matches!(
                ec,
                InstrAbortLowerEL
                    | InstrAbortCurrentEL
                    | PCAlignmentFault
                    | DataAbortLowerEL
                    | DataAbortCurrentEL
                    | WatchpointLowerEL
                    | WatchpointCurrentEL
            ),
        }
    }
}

/// Human readable print of the exception context.
impl fmt::Display for ExceptionContext {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "{}", self.esr_el1)?;

        if self.fault_address_valid() {
            writeln!(f, "FAR_EL1: {:#018x}", FAR_EL1.get() as usize)?;
        }

        writeln!(f, "{}", self.spsr_el1)?;
        writeln!(f, "ELR_EL1: {:#018x}", self.elr_el1)?;
        match symbols::lookup_symbol(memory::Address::new(self.elr_el1 as usize)) {
            Some(sym) => writeln!(f, "      Symbol: {:#}", symbols::demangle(sym.name()))?,
            None => writeln!(f, "      Symbol: Symbol not found")?,
        }
        writeln!(f)?;
        writeln!(f, "General purpose register:")?;

        #[rustfmt::skip]
        let alternating = |x| -> _ {
            if x % 2 == 0 { "   " } else { "\n" }
        };

        // Print two registers per line.
        for (i, reg) in self.gpr.iter().enumerate() {
            write!(f, "      x{: <2}: {: >#018x}{}", i, reg, alternating(i))?;
        }
        write!(f, "      lr : {:#018x}", self.lr)
    }
}

//--------------------------------------------------------------------------------------------------
// Public Code
//--------------------------------------------------------------------------------------------------
use crate::exception::PrivilegeLevel;

/// The processing element's current privilege level.
pub fn current_privilege_level() -> (PrivilegeLevel, &'static str) {
    let el = CurrentEL.read_as_enum(CurrentEL::EL);
    match el {
        Some(CurrentEL::EL::Value::EL2) => (PrivilegeLevel::Hypervisor, "EL2"),
        Some(CurrentEL::EL::Value::EL1) => (PrivilegeLevel::Kernel, "EL1"),
        Some(CurrentEL::EL::Value::EL0) => (PrivilegeLevel::User, "EL0"),
        _ => (PrivilegeLevel::Unknown, "Unknown"),
    }
}

/// Init exception handling by setting the exception vector base address register.
///
/// # Safety
///
/// - Changes the HW state of the executing core.
/// - The vector table and the symbol `__exception_vector_table_start` from the linker script must
///   adhere to the alignment and size constraints demanded by the ARMv8-A Architecture Reference
///   Manual.
pub unsafe fn handling_init() {
    unsafe {
        // Provided by exception.S.
        unsafe extern "Rust" {
            static __exception_vector_start: UnsafeCell<()>;
        }

        VBAR_EL1.set(__exception_vector_start.get() as u64);

        // Force VBAR update to complete before next instruction.
        barrier::isb(barrier::SY);
    }
}
