use core::arch::{asm, naked_asm};
use core::mem::MaybeUninit;

use super::Arch;
use crate::{
    AbiLease, BorrowInfo, IrqControlArg, IrqStatus, Lease, LeaseAttributes,
    Message, MessageOrNotification, ReplyFaultReason, ResponseCode, Sysnum,
    TaskDeath, TaskId, TimerSettings, Truncated,
};

/// The ARM M-profile implementation of the task's architecture interface.
///
/// This implementation uses `SVCall` instructions within `#[unsafe(naked)]`
/// stub functions to interact with the Hubris kernel.
pub(crate) struct ArmM;

impl Arch for ArmM {
    #[inline(always)]
    fn idle() {
        // Safety: `wfi` only pauses the core until an interrupt arrives and
        // does not touch memory, the stack, or condition flags.
        unsafe {
            asm!("wfi", options(nomem, nostack, preserves_flags));
        }
    }

    #[inline(always)]
    fn panic(msg: &[u8]) -> ! {
        unsafe { sys_panic_stub(msg.as_ptr(), msg.len()) }
    }

    #[inline(always)]
    fn send(
        target: TaskId,
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> Result<(ResponseCode, usize), TaskDeath> {
        let target_and_operation =
            u32::from(target.0) << 16 | u32::from(operation);
        let ret64 = unsafe {
            sys_send_stub(
                target_and_operation,
                outgoing.as_ptr(),
                outgoing.len(),
                incoming.as_mut_ptr(),
                incoming.len(),
                leases.as_ptr().cast(),
                leases.len(),
            )
        };
        let retval = ResponseCode(ret64 as u32);
        if let Ok(e) = TaskDeath::try_from(retval) {
            Err(e)
        } else {
            Ok((retval, (ret64 >> 32) as usize))
        }
    }

    #[inline(always)]
    fn send_to_kernel(
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> (ResponseCode, usize) {
        let target_and_operation =
            u32::from(TaskId::KERNEL.0) << 16 | u32::from(operation);
        let ret64 = unsafe {
            sys_send_stub(
                target_and_operation,
                outgoing.as_ptr(),
                outgoing.len(),
                incoming.as_mut_ptr(),
                incoming.len(),
                leases.as_ptr().cast(),
                leases.len(),
            )
        };
        let retval = ResponseCode(ret64 as u32);
        (retval, (ret64 >> 32) as usize)
    }

    #[inline(always)]
    fn recv<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
        from: Option<TaskId>,
    ) -> Result<MessageOrNotification<'a>, TaskDeath> {
        let mut out = MaybeUninit::<AbiRecvMessage>::uninit();
        let retval = unsafe {
            sys_recv_stub(
                incoming.as_mut_ptr().cast(),
                incoming.len(),
                notification_mask,
                from.map(|tid| 0x8000_0000 | u32::from(tid.0)).unwrap_or(0),
                out.as_mut_ptr(),
            )
        };

        let retval = ResponseCode(retval);
        if let Ok(e) = TaskDeath::try_from(retval) {
            return Err(e);
        }
        // Safety: our asm stub is responsible for fully initializing this
        // struct whether we succeed or fail.
        let rm = unsafe { out.assume_init() };
        if rm.sender as u16 == u16::from(TaskId::KERNEL) {
            Ok(MessageOrNotification::Notification(
                rm.operation_or_notification,
            ))
        } else {
            let data = if rm.sent_length <= incoming.len() {
                unsafe {
                    Ok(core::slice::from_raw_parts(
                        incoming.as_ptr().cast(),
                        rm.sent_length,
                    ))
                }
            } else {
                Err(Truncated)
            };
            Ok(MessageOrNotification::Message(Message {
                sender: TaskId(rm.sender as u16),
                operation: rm.operation_or_notification as u16,
                data,
                reply_capacity: rm.reply_capacity,
                lease_count: rm.lease_count,
            }))
        }
    }

    #[inline(always)]
    fn recv_msg<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        from: Option<TaskId>,
    ) -> Result<Message<'a>, TaskDeath> {
        let mut out = MaybeUninit::<AbiRecvMessage>::uninit();
        let retval = unsafe {
            sys_recv_stub(
                incoming.as_mut_ptr().cast(),
                incoming.len(),
                0,
                from.map(|tid| 0x8000_0000 | u32::from(tid.0)).unwrap_or(0),
                out.as_mut_ptr(),
            )
        };

        let retval = ResponseCode(retval);
        if let Ok(e) = TaskDeath::try_from(retval) {
            return Err(e);
        }
        // Safety: our asm stub is responsible for fully initializing this
        // struct whether we succeed or fail.
        let rm = unsafe { out.assume_init() };
        // We don't need to check the sender, we set the notification mask to 0.
        let data = if rm.sent_length <= incoming.len() {
            unsafe {
                Ok(core::slice::from_raw_parts(
                    incoming.as_ptr().cast(),
                    rm.sent_length,
                ))
            }
        } else {
            Err(Truncated)
        };
        Ok(Message {
            sender: TaskId(rm.sender as u16),
            operation: rm.operation_or_notification as u16,
            data,
            reply_capacity: rm.reply_capacity,
            lease_count: rm.lease_count,
        })
    }

    #[inline(always)]
    fn recv_open<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
    ) -> MessageOrNotification<'a> {
        let mut out = MaybeUninit::<AbiRecvMessage>::uninit();
        unsafe {
            sys_recv_stub(
                incoming.as_mut_ptr().cast(),
                incoming.len(),
                notification_mask,
                0,
                out.as_mut_ptr(),
            );
        }

        // Safety: our asm stub is responsible for fully initializing this
        // struct whether we succeed or fail.
        let rm = unsafe { out.assume_init() };
        if rm.sender as u16 == u16::from(TaskId::KERNEL) {
            MessageOrNotification::Notification(rm.operation_or_notification)
        } else {
            let data = if rm.sent_length <= incoming.len() {
                unsafe {
                    Ok(core::slice::from_raw_parts(
                        incoming.as_ptr().cast(),
                        rm.sent_length,
                    ))
                }
            } else {
                Err(Truncated)
            };
            MessageOrNotification::Message(Message {
                sender: TaskId(rm.sender as u16),
                operation: rm.operation_or_notification as u16,
                data,
                reply_capacity: rm.reply_capacity,
                lease_count: rm.lease_count,
            })
        }
    }

    #[inline(always)]
    fn recv_msg_open<'a>(incoming: &'a mut [MaybeUninit<u8>]) -> Message<'a> {
        let mut out = MaybeUninit::<AbiRecvMessage>::uninit();
        unsafe {
            sys_recv_stub(
                incoming.as_mut_ptr().cast(),
                incoming.len(),
                0, // notification mask
                0, // specific sender
                out.as_mut_ptr(),
            );
        }

        // Safety: our asm stub is responsible for fully initializing this
        // struct whether we succeed or fail.
        let rm = unsafe { out.assume_init() };
        // We don't need to check the sender, we set notification mask to 0.
        let data = if rm.sent_length <= incoming.len() {
            unsafe {
                Ok(core::slice::from_raw_parts(
                    incoming.as_ptr().cast(),
                    rm.sent_length,
                ))
            }
        } else {
            Err(Truncated)
        };
        Message {
            sender: TaskId(rm.sender as u16),
            operation: rm.operation_or_notification as u16,
            data,
            reply_capacity: rm.reply_capacity,
            lease_count: rm.lease_count,
        }
    }

    #[inline(always)]
    fn recv_notification(notification_mask: u32) -> u32 {
        let mut out = MaybeUninit::<AbiRecvMessage>::uninit();
        let retval = unsafe {
            sys_recv_stub(
                core::ptr::null_mut(),
                0,
                notification_mask,
                0x8000_0000 | u32::from(TaskId::KERNEL.0),
                out.as_mut_ptr(),
            )
        };

        // This can't actually fail.
        let _ = retval;

        let rm = unsafe { out.assume_init() };
        rm.operation_or_notification
    }

    #[inline(always)]
    fn reply(sender: TaskId, code: ResponseCode, message: &[u8]) {
        unsafe {
            sys_reply_stub(
                sender.0 as u32,
                code.0,
                message.as_ptr(),
                message.len(),
            )
        }
    }

    #[inline(always)]
    fn reply_fault(sender: TaskId, reason: ReplyFaultReason) {
        unsafe { sys_reply_fault_stub(sender.0 as u32, reason as u32) }
    }

    #[inline(always)]
    fn set_timer(deadline: Option<u64>, notifications: u32) {
        let raw_deadline = deadline.unwrap_or(0);
        unsafe {
            sys_set_timer_stub(
                deadline.is_some() as u32,
                raw_deadline as u32,
                (raw_deadline >> 32) as u32,
                notifications,
            )
        }
    }

    #[inline(always)]
    fn get_timer() -> TimerSettings {
        let mut out = MaybeUninit::<AbiTimerSettings>::uninit();
        unsafe {
            sys_get_timer_stub(out.as_mut_ptr());
        }
        // Safety: stub fully initializes output struct.
        let out = unsafe { out.assume_init() };

        TimerSettings {
            now: u64::from(out.now[0]) | u64::from(out.now[1]) << 32,
            alarm: if out.deadline_set != 0 {
                Some((
                    u64::from(out.deadline[0])
                        | u64::from(out.deadline[1]) << 32,
                    out.notification,
                ))
            } else {
                None
            },
        }
    }

    #[inline(always)]
    fn irq_control(bits: u32, control: IrqControlArg) {
        unsafe { sys_irq_control_stub(bits, control.bits()) }
    }

    #[inline(always)]
    fn irq_status(bits: u32) -> IrqStatus {
        let status = unsafe { sys_irq_status_stub(bits) };
        IrqStatus::from_bits_truncate(status)
    }

    #[inline(always)]
    fn borrow_read(
        lender: TaskId,
        index: usize,
        offset: usize,
        dest: &mut [u8],
    ) -> Option<usize> {
        let info64 = unsafe {
            sys_borrow_read_stub(
                lender.0 as u32,
                index as u32,
                offset as u32,
                dest.as_mut_ptr(),
                dest.len(),
            )
        };
        if info64 as u32 == 0 {
            Some((info64 >> 32) as usize)
        } else {
            None
        }
    }

    #[inline(always)]
    fn borrow_write(
        lender: TaskId,
        index: usize,
        offset: usize,
        src: &[u8],
    ) -> Option<usize> {
        let info64 = unsafe {
            sys_borrow_write_stub(
                lender.0 as u32,
                index as u32,
                offset as u32,
                src.as_ptr(),
                src.len(),
            )
        };
        if info64 as u32 == 0 {
            Some((info64 >> 32) as usize)
        } else {
            None
        }
    }

    #[inline(always)]
    fn borrow_info(lender: TaskId, index: usize) -> Option<BorrowInfo> {
        let mut info = MaybeUninit::<AbiBorrowInfo>::uninit();
        unsafe {
            sys_borrow_info_stub(
                lender.0 as u32,
                index as u32,
                info.as_mut_ptr(),
            );
        }
        // Safety: stub completely initializes record.
        let info = unsafe { info.assume_init() };

        if info.rc == 0 {
            Some(BorrowInfo {
                atts: LeaseAttributes::from_bits_truncate(info.atts),
                len: info.len as usize,
            })
        } else {
            None
        }
    }

    #[inline(always)]
    fn post(task: TaskId, notifications: u32) -> Result<(), TaskDeath> {
        let rc = unsafe { sys_post_stub(task.0 as u32, notifications) };
        let retval = ResponseCode(rc);
        if let Ok(e) = TaskDeath::try_from(retval) {
            Err(e)
        } else {
            Ok(())
        }
    }

    #[inline(always)]
    fn refresh_task_id(task_id: TaskId) -> TaskId {
        let tid = unsafe { sys_refresh_task_id_stub(task_id.0 as u32) };
        TaskId(tid as u16)
    }
}

/// The actual return register layout after a call to `recv`.
///
/// This lets us blit the return registers directly into this struct from the
/// assembly stub without having to think too much.
#[repr(C)]
struct AbiRecvMessage {
    sender: u32,
    operation_or_notification: u32,
    sent_length: usize,
    reply_capacity: usize,
    lease_count: usize,
}

/// A version of `TimerSettings` with its fields in exactly the order of the
/// return registers after a `get-timer` call.
///
/// This ensures that we can blit the return registers into this directly from
/// the asm stub, without having to think too much.
#[repr(C)]
struct AbiTimerSettings {
    now: [u32; 2],
    deadline_set: u32,
    deadline: [u32; 2],
    notification: u32,
}

#[repr(C)]
struct AbiBorrowInfo {
    rc: u32,
    atts: u32,
    len: u32,
}

/// Low-level send syscall stub.
///
/// # Safety
///
/// All pointer/length pairs must meet the validity rules for slice references,
/// and the outgoing, incoming, and lease regions may not overlap.
#[unsafe(naked)]
unsafe extern "C" fn sys_send_stub(
    _target_and_operation: u32,
    _outgoing_base: *const u8,
    _outgoing_len: usize,
    _incoming_base: *mut u8,
    _incoming_len: usize,
    _lease_base: *const AbiLease,
    _lease_count: usize,
) -> u64 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ We get the first four arguments in r0-r3, and the next three from the stack.
                @ We need one additional working register for the syscall number, for a total
                @ of eight.

                @ Stash the register values we're about to destroy.
                push {{r4-r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Load the three operands from the stack. We've pushed eight words onto
                @ the stack, so we need to address _past_ that.
                add r4, sp, #(8 * 4)
                ldm r4, {{r8-r10}}

                @ Copy up register operands.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Put the results into the function return position.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r11}}
                bx lr
                ",
                sysnum = const Sysnum::Send as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7, lr}}
                mov r4, r8
                mov r5, r9
                mov r6, r10
                mov r7, r11
                push {{r4-r7}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Load the three operands from the stack. We've pushed nine words onto
                @ the stack, so we need to address _past_ that.
                add r4, sp, #(9 * 4)
                ldm r4, {{r4-r6}}
                mov r8, r4
                mov r9, r5
                mov r10, r6

                @ Copy up register operands.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Put the results into the function return position.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r7}}
                mov r8, r4
                mov r9, r5
                mov r10, r6
                mov r11, r7
                pop {{r4-r7, pc}}
                ",
                sysnum = const Sysnum::Send as u32,
            )
        } else {
            compile_error!("missing sys_send_stub for ARM profile")
        }
    }
}

/// Low-level recv syscall stub.
///
/// # Safety
///
/// The incoming base/len pair must meet the validity rules for a slice
/// reference, `out` must be a valid writable pointer, and `incoming` and `out`
/// may not overlap.
#[unsafe(naked)]
unsafe extern "C" fn sys_recv_stub(
    _incoming_base: *mut u8,
    _incoming_len: usize,
    _notification_mask: u32,
    _sender_bits: u32,
    _out: *mut AbiRecvMessage,
) -> u32 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                @ Collect the final argument from the stack (our out-buffer pointer)
                @ into a register preserved across the syscall.
                ldr r3, [sp, #(8 * 4)]

                svc #0

                @ Status flag into return position.
                mov r0, r4
                @ Write the rest through our out-buffer pointer.
                stm r3, {{r5-r9}}

                @ Restore the registers.
                pop {{r4-r11}}
                bx lr
                ",
                sysnum = const Sysnum::Recv as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7, lr}}
                mov r4, r8
                mov r5, r9
                mov r6, r10
                mov r7, r11
                push {{r4-r7}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                @ Collect the final argument from the stack (our out-buffer pointer)
                @ into a register preserved across the syscall.
                ldr r3, [sp, #(9 * 4)]

                svc #0

                @ Status flag into return position.
                mov r0, r4
                @ Write the rest through our out-buffer pointer.
                stm r3!, {{r5-r7}}
                mov r5, r8
                mov r6, r9
                stm r3!, {{r5-r6}}

                @ Restore the registers.
                pop {{r4-r7}}
                mov r8, r4
                mov r9, r5
                mov r10, r6
                mov r11, r7
                pop {{r4-r7, pc}}
                ",
                sysnum = const Sysnum::Recv as u32,
            )
        } else {
            compile_error!("missing sys_recv_stub for ARM profile")
        }
    }
}

/// Low-level reply syscall stub.
///
/// # Safety
///
/// The `outgoing` base/len pair must meet the validity rules for a slice
/// reference.
#[unsafe(naked)]
unsafe extern "C" fn sys_reply_stub(
    _sender: u32,
    _code: u32,
    _outgoing_base: *const u8,
    _outgoing_len: usize,
) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Restore the registers.
                pop {{r4-r7, r11}}
                bx lr
                ",
                sysnum = const Sysnum::Reply as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7, lr}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r7, pc}}
                ",
                sysnum = const Sysnum::Reply as u32,
            )
        } else {
            compile_error!("missing sys_reply_stub for ARM profile")
        }
    }
}

/// Low-level reply-fault syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_reply_fault_stub(_sender: u32, _reason: u32) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r5, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments 0-1 into the correct registers.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Restore the registers.
                pop {{r4-r5, r11}}
                bx lr
                ",
                sysnum = const Sysnum::ReplyFault as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r5}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments 0-1 into the correct registers.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r5}}
                bx lr
                ",
                sysnum = const Sysnum::ReplyFault as u32,
            )
        } else {
            compile_error!("missing sys_reply_fault_stub for ARM profile")
        }
    }
}

/// Low-level panic syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_panic_stub(_msg: *const u8, _len: usize) -> ! {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values we're about to destroy, to make
                @ reconstructing the task's state at panic easier. (Since the
                @ task won't resume, these will never get popped.)
                push {{r4, r5, r11, lr}}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1
                mov r11, #{sysnum}

                svc #0
                udf #0xad
                ",
                sysnum = const Sysnum::Panic as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy, to make
                @ reconstructing the task's state at panic easier. (Since the
                @ task won't resume, these will never get popped.)
                push {{r4, r5, lr}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0
                udf #0xad
                ",
                sysnum = const Sysnum::Panic as u32,
            )
        } else {
            compile_error!("missing sys_panic_stub for ARM profile")
        }
    }
}

/// Low-level set-timer syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_set_timer_stub(
    _enable: u32,
    _raw_deadline_lo: u32,
    _raw_deadline_hi: u32,
    _notifications: u32,
) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Restore the registers.
                pop {{r4-r7, r11}}
                bx lr
                ",
                sysnum = const Sysnum::SetTimer as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values we're about to destroy.
                push {{r4-r7}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments 0-3 into the correct registers.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r7}}
                bx lr
                ",
                sysnum = const Sysnum::SetTimer as u32,
            )
        } else {
            compile_error!("missing sys_set_timer_stub for ARM profile")
        }
    }
}

/// Low-level get-timer syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_get_timer_stub(_out: *mut AbiTimerSettings) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that will be destroyed by the returned data.
                push {{r4-r9, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                svc #0

                @ Copy outputs into the return struct.
                stm r0, {{r4-r9}}

                @ Restore the registers.
                pop {{r4-r9, r11}}
                bx lr
                ",
                sysnum = const Sysnum::GetTimer as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that will be destroyed by the returned data.
                push {{r4-r7}}
                mov r4, r8
                mov r5, r9
                mov r6, r11
                push {{r4-r6}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                svc #0

                @ Copy outputs into the return struct.
                stm r0!, {{r4-r7}}
                mov r4, r8
                mov r5, r9
                stm r0!, {{r4-r5}}

                @ Restore the registers.
                pop {{r4-r6}}
                mov r8, r4
                mov r9, r5
                mov r11, r6
                pop {{r4-r7}}
                bx lr
                ",
                sysnum = const Sysnum::GetTimer as u32,
            )
        } else {
            compile_error!("missing sys_get_timer_stub for ARM profile")
        }
    }
}

/// Low-level irq-control syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_irq_control_stub(_bits: u32, _status: u32) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r5, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Restore the registers.
                pop {{r4-r5, r11}}
                bx lr
                ",
                sysnum = const Sysnum::IrqControl as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r5}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r5}}
                bx lr
                ",
                sysnum = const Sysnum::IrqControl as u32,
            )
        } else {
            compile_error!("missing sys_irq_control_stub for ARM profile")
        }
    }
}

/// Low-level borrow-read syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_borrow_read_stub(
    _tid_bits: u32,
    _index: u32,
    _offset: u32,
    _dest: *mut u8,
    _dest_len: usize,
) -> u64 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r8, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3
                ldr r8, [sp, #(6 * 4)]

                svc #0

                @ Copy outputs into place.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r8, r11}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowRead as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r7}}
                mov r4, r8
                mov r5, r11
                push {{r4-r5}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                ldr r4, [sp, #(6 * 4)]
                mov r8, r4
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Copy outputs into place.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r5}}
                mov r8, r4
                mov r11, r5
                pop {{r4-r7}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowRead as u32,
            )
        } else {
            compile_error!("missing sys_borrow_read_stub for ARM profile")
        }
    }
}

/// Low-level borrow-write syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_borrow_write_stub(
    _tid_bits: u32,
    _index: u32,
    _offset: u32,
    _src: *const u8,
    _src_len: usize,
) -> u64 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r8, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3
                ldr r8, [sp, #(6 * 4)]

                svc #0

                @ Copy outputs into place.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r8, r11}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowWrite as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r7}}
                mov r4, r8
                mov r5, r11
                push {{r4-r5}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                ldr r4, [sp, #(6 * 4)]
                mov r8, r4
                mov r4, r0
                mov r5, r1
                mov r6, r2
                mov r7, r3

                svc #0

                @ Copy outputs into place.
                mov r0, r4
                mov r1, r5

                @ Restore the registers.
                pop {{r4-r5}}
                mov r8, r4
                mov r11, r5
                pop {{r4-r7}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowWrite as u32,
            )
        } else {
            compile_error!("missing sys_borrow_write_stub for ARM profile")
        }
    }
}

/// Low-level borrow-info syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_borrow_info_stub(
    _tid_bits: u32,
    _index: u32,
    _out: *mut AbiBorrowInfo,
) {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments and receive
                @ results.
                push {{r4-r6, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Copy outputs into place.
                stm r2, {{r4, r5, r6}}

                @ Restore the registers.
                pop {{r4-r6, r11}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowInfo as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments and receive
                @ results.
                push {{r4-r6}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Copy outputs into place.
                stm r2!, {{r4, r5, r6}}

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r6}}
                bx lr
                ",
                sysnum = const Sysnum::BorrowInfo as u32,
            )
        } else {
            compile_error!("missing sys_borrow_info_stub for ARM profile")
        }
    }
}

/// Low-level post syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_post_stub(_tid_bits: u32, _notification: u32) -> u32 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r5, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Copy outputs into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4-r5, r11}}
                bx lr
                ",
                sysnum = const Sysnum::Post as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4-r5}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move arguments into place.
                mov r4, r0
                mov r5, r1

                svc #0

                @ Copy outputs into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4-r5}}
                bx lr
                ",
                sysnum = const Sysnum::Post as u32,
            )
        } else {
            compile_error!("missing sys_post_stub for ARM profile")
        }
    }
}

/// Low-level refresh-task-id syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_refresh_task_id_stub(_tid_bits: u32) -> u32 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move argument into place.
                mov r4, r0

                svc #0

                @ Copy output into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4, r11}}
                bx lr
                ",
                sysnum = const Sysnum::RefreshTaskId as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move argument into place.
                mov r4, r0

                svc #0

                @ Copy output into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4}}
                bx lr
                ",
                sysnum = const Sysnum::RefreshTaskId as u32,
            )
        } else {
            compile_error!("missing sys_refresh_task_id_stub for ARM profile")
        }
    }
}

/// Low-level irq-status syscall stub.
#[unsafe(naked)]
unsafe extern "C" fn sys_irq_status_stub(_mask: u32) -> u32 {
    cfg_if::cfg_if! {
        if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4, r11}}

                @ Materialize the sysnum constant.
                mov r11, #{sysnum}

                @ Move argument into place.
                mov r4, r0

                svc #0

                @ Copy output into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4, r11}}
                bx lr
                ",
                sysnum = const Sysnum::IrqStatus as u32,
            )
        } else if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Stash the register values that we'll use to carry arguments.
                push {{r4}}
                mov r4, r11
                push {{r4}}

                @ Materialize the sysnum constant.
                movs r4, #{sysnum}
                mov r11, r4

                @ Move argument into place.
                mov r4, r0

                svc #0

                @ Copy output into place.
                mov r0, r4

                @ Restore the registers.
                pop {{r4}}
                mov r11, r4
                pop {{r4}}
                bx lr
                ",
                sysnum = const Sysnum::IrqStatus as u32,
            )
        } else {
            compile_error!("missing sys_irq_status_stub for ARM profile")
        }
    }
}

/// This is the entry point for the task, invoked by the kernel. Its job is to
/// set up our memory before jumping to user-defined `main`.
#[cfg(feature = "startup")]
#[doc(hidden)]
#[no_mangle]
#[link_section = ".text.start"]
#[unsafe(naked)]
pub unsafe extern "C" fn _start() -> ! {
    extern "Rust" {
        fn main() -> !;
    }

    cfg_if::cfg_if! {
        if #[cfg(any(armv6m, armv8m_base))] {
            naked_asm!("
                @ Copy data initialization image into data section.
                @ Note: this assumes that both source and destination are 32-bit
                @ aligned and padded to 4-byte boundary.

                ldr r0, =__edata            @ upper bound of output
                ldr r1, =__sidata           @ start of source image
                ldr r2, =__sdata            @ start of output

                b 1f                        @ jump to loop tail to detect empty .data

            2:  ldm r1!, {{r3}}             @ read and advance source
                stm r2!, {{r3}}             @ write and advance dest

            1:  cmp r2, r0                  @ done yet?
                bne 2b                      @ if not, repeat.

                @ Zero BSS section.

                ldr r0, =__ebss             @ upper bound of zeroed region
                ldr r1, =__sbss             @ lower bound
                movs r2, #0                 @ the all-important constant

                b 1f                        @ handle empty .bss

            2:  stm r1!, {{r2}}             @ zero one word and increment pointer
            1:  cmp r1, r0                  @ done yet?
                bne 2b                      @ no? continue.

                @ Be extra careful to ensure that those side effects are
                @ visible to the user program.
                dsb                         @ complete all writes
                isb                         @ and flush the pipeline

                @ Now, to the user entry point. We call it in case it
                @ returns. (It's not supposed to.) We reference it through
                @ a sym operand because it's a Rust func and may be mangled.
                bl {main}

                @ Should main return... kill it.
                udf #0xad
                ",
                main = sym main,
            )
        } else if #[cfg(any(armv7m, armv8m_main))] {
            naked_asm!("
                @ Copy data initialization image into data section.
                @ Note: this assumes that both source and destination are 32-bit
                @ aligned and padded to 4-byte boundary.

                movw r0, #:lower16:__edata  @ upper bound in r0
                movt r0, #:upper16:__edata

                movw r1, #:lower16:__sidata @ source in r1
                movt r1, #:upper16:__sidata

                movw r2, #:lower16:__sdata  @ dest in r2
                movt r2, #:upper16:__sdata

                b 1f                        @ check for zero-sized data

            2:  ldr r3, [r1], #4            @ read and advance source
                str r3, [r2], #4            @ write and advance dest

            1:  cmp r2, r0                  @ has dest reached the upper bound?
                bne 2b                      @ if not, repeat

                @ Zero BSS section.

                movw r0, #:lower16:__ebss   @ upper bound in r0
                movt r0, #:upper16:__ebss

                movw r1, #:lower16:__sbss   @ base in r1
                movt r1, #:upper16:__sbss

                movs r2, #0                 @ materialize a zero

                b 1f                        @ check for zero-sized BSS

            2:  str r2, [r1], #4            @ zero one word and advance

            1:  cmp r1, r0                  @ has base reached bound?
                bne 2b                      @ if not, repeat

                @ Be extra careful to ensure that those side effects are
                @ visible to the user program.
                dsb                         @ complete all writes
                isb                         @ and flush the pipeline

                @ Now, to the user entry point. We call it in case it
                @ returns. (It's not supposed to.) We reference it through
                @ a sym operand because it's a Rust func and may be mangled.
                bl {main}

                @ Should main return... kill it.
                udf #0xad
                ",
                main = sym main,
            )
        } else {
            compile_error!("unrecognized target for start code")
        }
    }
}
