//! Toasts (`toaster.tsx`, `lib/toasts.ts`): short messages bottom right, each leaving on its own after 4.5 s, with
//! optional actions (Undo, Jump).
//!
//! At most `limits::TOASTS` show; a newer one drops the oldest. Each toast owns its timer: [`Toasts::push`] returns a
//! `Task` that sleeps and then sends [`ToastMsg::Expire`], and the toast holds the task's abort handle, so a toast that
//! goes early (dismissed, acted on, pushed out) takes its timer with it. With no toasts, nothing runs.

use std::collections::VecDeque;
use std::time::Duration;

use iced::task::Handle;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Alignment, Element, Length, Task};

use super::fonts;
use super::icons::{Icon, Icons};
use super::limits;
use super::style;
use super::tokens::{FS_SM, S2, S3, S4, TOAST_W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

pub struct Toast<A> {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub actions: Vec<(String, A)>,
    _timer: Handle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastMsg<A> {
    /// The toast's time is up.
    Expire(u64),
    /// The user picked one of its actions.
    Act(u64, A),
}

pub struct Toasts<A> {
    items: VecDeque<Toast<A>>,
    next: u64,
}

impl<A> Default for Toasts<A> {
    fn default() -> Self {
        Self { items: VecDeque::new(), next: 1 }
    }
}

impl<A: Clone + Send + 'static> Toasts<A> {
    /// Shows a toast; map the task to your message and route its output to [`Toasts::update`].
    pub fn push(&mut self, kind: ToastKind, text: impl Into<String>, actions: Vec<(String, A)>) -> Task<ToastMsg<A>> {
        self.push_for(kind, text, actions, Duration::from_millis(limits::TOAST_MS))
    }

    pub fn push_for(&mut self, kind: ToastKind, text: impl Into<String>, actions: Vec<(String, A)>, stay: Duration) -> Task<ToastMsg<A>> {
        let id = self.next;
        self.next += 1;
        let (task, handle) = Task::future(async move { tokio::time::sleep(stay).await }).map(move |_| ToastMsg::Expire(id)).abortable();
        if self.items.len() == limits::TOASTS {
            self.items.pop_front();
        }
        self.items.push_back(Toast { id, kind, text: text.into(), actions, _timer: handle.abort_on_drop() });
        task
    }

    /// Removes the toast the message is about. Returns the action the user picked, for the app to run.
    pub fn update(&mut self, msg: ToastMsg<A>) -> Option<A> {
        let (id, action) = match msg {
            ToastMsg::Expire(id) => (id, None),
            ToastMsg::Act(id, action) => (id, Some(action)),
        };
        let before = self.items.len();
        self.items.retain(|t| t.id != id);
        action.filter(|_| self.items.len() < before)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Toast<A>> {
        self.items.iter()
    }

    /// The stack, bottom right of a full-window layer; put it on top of the app in a `stack`. Empty when there are
    /// no toasts.
    pub fn view<'a, M: Clone + 'a>(&'a self, icons: &Icons, on: impl Fn(ToastMsg<A>) -> M + 'a) -> Element<'a, M> {
        if self.items.is_empty() {
            return Space::new().into();
        }
        let cards = self.items.iter().map(|t| {
            let glyph = match t.kind {
                ToastKind::Info => icons.themed(Icon::Info, 16.0, |p| p.link),
                ToastKind::Error => icons.themed(Icon::CircleAlert, 16.0, |p| p.danger_text),
            };
            let words = text(t.text.as_str()).size(FS_SM).style(if t.kind == ToastKind::Error { style::text::strong } else { style::text::body });
            let mut line = row![container(glyph).padding([2.0, 0.0]), words].spacing(S2).align_y(Alignment::Start);
            if !t.actions.is_empty() {
                let actions = t.actions.iter().map(|(label, action)| {
                    button(text(label.as_str()).size(FS_SM).font(fonts::SEMIBOLD).style(style::text::accent))
                        .on_press(on(ToastMsg::Act(t.id, action.clone())))
                        .padding(0)
                        .style(style::button::link)
                        .into()
                });
                line = line.push(column(actions).spacing(4).align_x(Alignment::End));
            }
            // As wide as its text, up to the stack's 360 px (`max-w-[min(360px,90vw)]`).
            container(line).padding([S3, S4]).style(style::container::toast).into()
        });
        let stack = column(cards).spacing(S2).max_width(TOAST_W).align_x(Alignment::End);
        container(stack).align_right(Length::Fill).align_bottom(Length::Fill).padding(S4).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn at_most_eight_show_and_the_oldest_goes_first() {
        let mut toasts: Toasts<()> = Toasts::default();
        for i in 0..12 {
            let _ = toasts.push(ToastKind::Info, format!("t{i}"), vec![]);
        }
        assert_eq!(toasts.len(), limits::TOASTS);
        assert_eq!(toasts.iter().next().map(|t| t.text.as_str()), Some("t4"));
    }

    #[tokio::test]
    async fn expiry_and_actions_remove_their_toast_once() {
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Undo;
        let mut toasts = Toasts::default();
        let _ = toasts.push(ToastKind::Info, "Moved", vec![("Undo".into(), Undo)]);
        let _ = toasts.push(ToastKind::Error, "Failed", vec![]);
        let (a, b) = (toasts.iter().next().unwrap().id, toasts.iter().nth(1).unwrap().id);
        assert_eq!(toasts.update(ToastMsg::Act(a, Undo)), Some(Undo));
        assert_eq!(toasts.update(ToastMsg::Act(a, Undo)), None, "a second click on a gone toast does nothing");
        assert_eq!(toasts.update(ToastMsg::Expire(b)), None);
        assert!(toasts.is_empty());
    }

    #[tokio::test]
    async fn the_timer_task_sends_expire() {
        use iced::futures::StreamExt;
        let mut toasts: Toasts<()> = Toasts::default();
        let task = toasts.push_for(ToastKind::Info, "soon", vec![], Duration::from_millis(5));
        let id = toasts.iter().next().unwrap().id;
        let mut stream = iced_runtime::task::into_stream(task).expect("a timer");
        let mut got = None;
        while let Some(action) = stream.next().await {
            if let iced_runtime::Action::Output(msg) = action {
                got = Some(msg);
            }
        }
        assert_eq!(got, Some(ToastMsg::Expire(id)));
    }
}
