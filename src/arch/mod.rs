//! Target-specific syscall implementations.
//!
//! The syscalls every target must provide are defined by the [`Arch`] trait,
//! and the crate root wraps each of them in a public `sys_*` function.

use core::mem::MaybeUninit;

use crate::{
    BorrowInfo, IrqControlArg, IrqStatus, Lease, Message,
    MessageOrNotification, ReplyFaultReason, ResponseCode, TaskDeath, TaskId,
    TimerSettings,
};

cfg_if::cfg_if! {
    if #[cfg(any(armv6m, armv7m, armv8m_base, armv8m_main))] {
        mod arm_m;
        pub(crate) use arm_m::ArmM as ArchImpl;
    } else {
        mod fake;
        pub(crate) use fake::Fake as ArchImpl;
    }
}

/// Syscalls a task can make, as implemented for the target it runs on.
pub(crate) trait Arch {
    fn idle();

    fn panic(msg: &[u8]) -> !;

    fn send(
        target: TaskId,
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> Result<(ResponseCode, usize), TaskDeath>;

    fn send_to_kernel(
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> (ResponseCode, usize);

    fn recv<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
        from: Option<TaskId>,
    ) -> Result<MessageOrNotification<'a>, TaskDeath>;

    fn recv_msg<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        from: Option<TaskId>,
    ) -> Result<Message<'a>, TaskDeath>;

    fn recv_open<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
    ) -> MessageOrNotification<'a>;

    fn recv_msg_open<'a>(incoming: &'a mut [MaybeUninit<u8>]) -> Message<'a>;

    fn recv_notification(notification_mask: u32) -> u32;

    fn reply(sender: TaskId, code: ResponseCode, message: &[u8]);

    fn reply_fault(sender: TaskId, reason: ReplyFaultReason);

    fn set_timer(deadline: Option<u64>, bitmask: u32);

    fn get_timer() -> TimerSettings;

    fn irq_control(notification_mask: u32, control: IrqControlArg);

    fn irq_status(notification_mask: u32) -> IrqStatus;

    fn borrow_read(
        lender: TaskId,
        index: usize,
        offset: usize,
        dest: &mut [u8],
    ) -> Option<usize>;

    fn borrow_write(
        lender: TaskId,
        index: usize,
        offset: usize,
        src: &[u8],
    ) -> Option<usize>;

    fn borrow_info(lender: TaskId, index: usize) -> Option<BorrowInfo>;

    fn post(task: TaskId, notifications: u32) -> Result<(), TaskDeath>;

    fn refresh_task_id(task_id: TaskId) -> TaskId;
}
