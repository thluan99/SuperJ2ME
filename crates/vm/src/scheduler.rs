use std::collections::VecDeque;
use std::time::Instant;
use crate::frame::Frame;
use crate::value::ObjectId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThreadId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadState {
    Runnable,
    SleepingUntil(Instant),
    WaitingMonitor(ObjectId),
    WaitingNotify {
        monitor: ObjectId,
        deadline: Option<Instant>,
    },
    Finished,
}

#[derive(Debug, Clone)]
pub struct VmThread {
    pub id: ThreadId,
    pub name: String,
    pub frames: Vec<Frame>,
    pub state: ThreadState,
    pub java_obj: Option<ObjectId>,
    pub priority: i32,
}

impl VmThread {
    pub fn new(id: ThreadId, name: impl Into<String>, java_obj: Option<ObjectId>) -> Self {
        Self {
            id,
            name: name.into(),
            frames: Vec::new(),
            state: ThreadState::Runnable,
            java_obj,
            priority: 5,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.state != ThreadState::Finished
    }
}

#[derive(Debug, Default, Clone)]
pub struct MonitorState {
    pub owner: Option<ThreadId>,
    pub reentry_count: u32,
    pub waiters: VecDeque<ThreadId>,
}
