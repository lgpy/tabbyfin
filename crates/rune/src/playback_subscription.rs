//! Headless Rune fixture for generation-tagged playback update subscriptions.
//!
//! Right starts and registers a generation and retains its sender/subscription. `s` sends to the
//! oldest subscription, `e` retires that generation without dropping its subscription, and `d`
//! drains the oldest subscription. The elements expose delivery order and apply-time liveness;
//! this is not a production controller or an async player runtime.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::playback::{FencedSubscription, Retirement, SessionBook};
use tabbyfin_core::runtime::{Sender, channel};

struct Subscription {
    sender: Sender<String>,
    receiver: FencedSubscription<String, String>,
    sent: usize,
}

/// State inspected by the headless tests. Retired subscriptions stay in this vector deliberately.
#[derive(Default)]
pub struct State {
    book: SessionBook<String>,
    subscriptions: Vec<Subscription>,
    deliveries: Vec<String>,
    action: Option<String>,
}

impl State {
    fn start(&mut self) {
        let generation = self.book.start();
        assert!(self.book.register(generation, format!("item-{generation}")));
        let (sender, receiver) = channel(|| {});
        let receiver = self.book.fenced_subscription(generation, receiver);
        self.subscriptions.push(Subscription {
            sender,
            receiver,
            sent: 0,
        });
        self.action = Some(format!("started-{generation}"));
    }

    fn send_oldest(&mut self) {
        let Some(subscription) = self.subscriptions.first_mut() else {
            self.action = Some("sent-none".to_owned());
            return;
        };
        subscription.sent += 1;
        let generation = subscription.receiver.generation();
        let event = format!("update-{generation}-{}", subscription.sent);
        let sent = subscription.sender.send(event).is_ok();
        self.action = Some(if sent {
            format!("sent-{generation}")
        } else {
            format!("send-failed-{generation}")
        });
    }

    fn end_oldest(&mut self) {
        let Some(subscription) = self.subscriptions.first() else {
            self.action = Some("ended-none".to_owned());
            return;
        };
        let generation = subscription.receiver.generation();
        let retired = match self.book.retire(generation) {
            Retirement::Registered(value) => {
                self.book.release(generation);
                value
            }
            Retirement::Pending => "pending".to_owned(),
            Retirement::Absent => "absent".to_owned(),
        };
        self.action = Some(format!("ended-{generation}-{retired}"));
    }

    fn drain_oldest(&mut self) {
        let Some(subscription) = self.subscriptions.first_mut() else {
            self.action = Some("drained-none".to_owned());
            return;
        };
        let generation = subscription.receiver.generation();
        let live = subscription.receiver.is_live_current();
        let events: Vec<String> = subscription
            .receiver
            .drain()
            .map(|event| format!("{generation}:{event}"))
            .collect();
        let count = events.len();
        self.deliveries.extend(events);
        self.action = Some(format!("drained-{generation}-{live}-{count}"));
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for subscription in &state.subscriptions {
        let live = subscription.receiver.is_live_current();
        let status = format!("{}-{}", subscription.receiver.generation(), live);
        page = page.child(text(status.as_str()).key(format!("subscription-{status}")));
    }
    for (index, delivery) in state.deliveries.iter().enumerate() {
        page = page.child(text(delivery.as_str()).key(format!("delivery-{index}-{delivery}")));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Right/S/E/D are only fixture mappings around the shared book and subscription.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Right => {
            state.start();
            true
        }
        Key::Text(key) if key == "s" => {
            state.send_oldest();
            true
        }
        Key::Text(key) if key == "e" => {
            state.end_oldest();
            true
        }
        Key::Text(key) if key == "d" => {
            state.drain_oldest();
            true
        }
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune playback subscription harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};

    use super::*;

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn text_key(key: &str) -> Key {
        Key::Text(key.to_owned())
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn current_delivery_projects_its_generation_and_liveness() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        press(&mut rt, text_key("s"));
        press(&mut rt, text_key("d"));

        assert_eq!(keys(&rt, "subscription-"), ["subscription-1-true"]);
        assert_eq!(keys(&rt, "delivery-"), ["delivery-0-1:update-1-1"]);
        assert_eq!(keys(&rt, "action-"), ["action-drained-1-true-1"]);
    }

    #[test]
    fn superseded_and_retired_delivery_remains_lossless_but_not_current() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        press(&mut rt, text_key("s"));
        press(&mut rt, Key::Right);
        assert_eq!(
            keys(&rt, "subscription-"),
            ["subscription-1-false", "subscription-2-true"]
        );

        press(&mut rt, text_key("s"));
        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-ended-1-item-1"]);
        press(&mut rt, text_key("s"));
        press(&mut rt, text_key("d"));

        assert_eq!(
            keys(&rt, "delivery-"),
            [
                "delivery-0-1:update-1-1",
                "delivery-1-1:update-1-2",
                "delivery-2-1:update-1-3",
            ]
        );
        assert_eq!(keys(&rt, "action-"), ["action-drained-1-false-3"]);
        assert_eq!(
            keys(&rt, "subscription-"),
            ["subscription-1-false", "subscription-2-true"]
        );
    }
}
