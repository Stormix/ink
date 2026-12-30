//! Composer decisions shared with the desktop behavior checks.

#[derive(Default)]
pub enum Typing {
    #[default]
    Idle,
    Changed(u64),
    Wet {
        thread: u64,
        until: f64,
    },
}

impl Typing {
    pub fn active(&self, id: u64) -> bool {
        matches!(*self, Self::Changed(thread) | Self::Wet { thread, .. } if thread == id)
    }

    pub fn poll(&mut self, now: f64) -> Option<f64> {
        match *self {
            Self::Idle => return None,
            Self::Changed(thread) => {
                *self = Self::Wet {
                    thread,
                    until: now + 1.1,
                }
            }
            Self::Wet { until, .. } if now >= until => *self = Self::Idle,
            Self::Wet { .. } => {}
        }
        match *self {
            Self::Wet { until, .. } => Some(until),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowUp {
    SteerOrQueue,
    Queue,
}

pub fn follow_up(
    sending: bool,
    writable: bool,
    message: bool,
    can_steer: bool,
) -> Option<FollowUp> {
    (sending && writable && message).then_some(if can_steer {
        FollowUp::SteerOrQueue
    } else {
        FollowUp::Queue
    })
}

pub fn travel(reduced: bool, working: bool, width: f32) -> (f32, f32) {
    if reduced {
        (0., 0.)
    } else if working {
        (width, 0.)
    } else {
        (0., -200.)
    }
}
