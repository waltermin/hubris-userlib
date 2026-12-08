//! "Fake" syscall implementation for non-Hubris host targets.
//!
//! This allows `userlib` to compile on host platforms for `cargo doc`,
//! `cargo check`, and `rust-analyzer`.

use core::mem::MaybeUninit;

use super::Arch;
use crate::{
    BorrowInfo, IrqControlArg, IrqStatus, Lease, Message,
    MessageOrNotification, ReplyFaultReason, ResponseCode, TaskDeath, TaskId,
    TimerSettings,
};

pub(crate) struct Fake;

impl Arch for Fake {
    fn idle() {
        unimplemented!();
    }

    fn panic(msg: &[u8]) -> ! {
        let _ = msg;
        unimplemented!();
    }

    fn send(
        target: TaskId,
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> Result<(ResponseCode, usize), TaskDeath> {
        let _ = (target, operation, outgoing, incoming, leases);
        unimplemented!()
    }

    fn send_to_kernel(
        operation: u16,
        outgoing: &[u8],
        incoming: &mut [u8],
        leases: &[Lease<'_>],
    ) -> (ResponseCode, usize) {
        let _ = (operation, outgoing, incoming, leases);
        unimplemented!()
    }

    fn recv<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
        from: Option<TaskId>,
    ) -> Result<MessageOrNotification<'a>, TaskDeath> {
        let _ = (incoming, notification_mask, from);
        unimplemented!()
    }

    fn recv_msg<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        from: Option<TaskId>,
    ) -> Result<Message<'a>, TaskDeath> {
        let _ = (incoming, from);
        unimplemented!()
    }

    fn recv_open<'a>(
        incoming: &'a mut [MaybeUninit<u8>],
        notification_mask: u32,
    ) -> MessageOrNotification<'a> {
        let _ = (incoming, notification_mask);
        unimplemented!()
    }

    fn recv_msg_open<'a>(incoming: &'a mut [MaybeUninit<u8>]) -> Message<'a> {
        let _ = incoming;
        unimplemented!()
    }

    fn recv_notification(notification_mask: u32) -> u32 {
        let _ = notification_mask;
        unimplemented!()
    }

    fn reply(sender: TaskId, code: ResponseCode, message: &[u8]) {
        let _ = (sender, code, message);
        unimplemented!()
    }

    fn reply_fault(sender: TaskId, reason: ReplyFaultReason) {
        let _ = (sender, reason);
        unimplemented!()
    }

    fn set_timer(deadline: Option<u64>, bitmask: u32) {
        let _ = (deadline, bitmask);
        unimplemented!()
    }

    fn get_timer() -> TimerSettings {
        unimplemented!()
    }

    fn irq_control(notification_mask: u32, control: IrqControlArg) {
        let _ = (notification_mask, control);
        unimplemented!()
    }

    fn irq_status(notification_mask: u32) -> IrqStatus {
        let _ = notification_mask;
        unimplemented!()
    }

    fn borrow_read(
        lender: TaskId,
        index: usize,
        offset: usize,
        dest: &mut [u8],
    ) -> Option<usize> {
        let _ = (lender, index, offset, dest);
        unimplemented!()
    }

    fn borrow_write(
        lender: TaskId,
        index: usize,
        offset: usize,
        src: &[u8],
    ) -> Option<usize> {
        let _ = (lender, index, offset, src);
        unimplemented!()
    }

    fn borrow_info(lender: TaskId, index: usize) -> Option<BorrowInfo> {
        let _ = (lender, index);
        unimplemented!()
    }

    fn post(task: TaskId, notifications: u32) -> Result<(), TaskDeath> {
        let _ = (task, notifications);
        unimplemented!()
    }

    fn refresh_task_id(task_id: TaskId) -> TaskId {
        let _ = task_id;
        unimplemented!()
    }
}
