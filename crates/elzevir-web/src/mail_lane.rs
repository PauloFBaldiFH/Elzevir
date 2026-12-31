// SPDX-License-Identifier: GPL-3.0-or-later
//! The way out of the mails a visitor's request sends at once: the links of a new password
//! and of a registration (docs/specs/opac/patron-account.md, items 31 and 42).
//!
//! They go by threads of their own. A mail server that does not answer holds these, and
//! never the ones that serve the desk and the catalog.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use elzevir_app::notices::MailNow;
use tokio::sync::oneshot;

/// Mails that go at the same time.
const SENDERS: usize = 2;
/// Mails that wait for a sender; one more is refused.
const WAITING: usize = 32;
/// The longest a mail waits and is sent, after which it counts as not sent.
const LONGEST: Duration = Duration::from_secs(30);

/// One message on its way.
struct Letter {
    mail: Arc<dyn MailNow>,
    to: String,
    subject: String,
    body: String,
    sent: oneshot::Sender<bool>,
}

/// The threads that send, which start with the first mail and end with the server.
#[derive(Default)]
pub(crate) struct MailLane(OnceLock<SyncSender<Letter>>);

impl MailLane {
    /// Sends a message and says whether it went. It holds no thread while it waits.
    pub(crate) async fn send(
        &self,
        mail: &Arc<dyn MailNow>,
        to: String,
        (subject, body): (String, String),
    ) -> bool {
        let (sent, answer) = oneshot::channel();
        let letter = Letter {
            mail: Arc::clone(mail),
            to,
            subject,
            body,
            sent,
        };
        self.0.get_or_init(open).try_send(letter).is_ok()
            && matches!(tokio::time::timeout(LONGEST, answer).await, Ok(Ok(true)))
    }
}

/// Starts the senders. Without any, every mail is refused.
fn open() -> SyncSender<Letter> {
    let (give, take) = sync_channel(WAITING);
    let take = Arc::new(Mutex::new(take));
    for _ in 0..SENDERS {
        let take = Arc::clone(&take);
        // A sender that cannot start leaves the mails to the other one.
        drop(
            std::thread::Builder::new()
                .name("elzevir-mail".to_owned())
                .spawn(move || deliver(&take)),
        );
    }
    give
}

fn deliver(take: &Mutex<Receiver<Letter>>) {
    loop {
        // The lock is held while waiting for a letter, never while one goes.
        let next = take.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(letter) = next else { return };
        // Who asked for it gave up waiting.
        if letter.sent.is_closed() {
            continue;
        }
        let went = letter
            .mail
            .send_now(&letter.to, &letter.subject, &letter.body)
            .is_ok();
        // Nobody may be waiting any longer.
        let _unheard = letter.sent.send(went);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::notices::MailNowError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A mail server that answers nothing until the test ends.
    struct Mute(Mutex<Receiver<()>>, AtomicUsize);

    impl MailNow for Mute {
        fn send_now(&self, _: &str, _: &str, _: &str) -> Result<(), MailNowError> {
            self.1.fetch_add(1, Ordering::SeqCst);
            drop(self.0.lock().map(|end| end.recv()));
            Err(MailNowError("mute".to_owned()))
        }
    }

    struct Good;

    impl MailNow for Good {
        fn send_now(&self, to: &str, _: &str, _: &str) -> Result<(), MailNowError> {
            (to != "refused")
                .then_some(())
                .ok_or_else(|| MailNowError(to.to_owned()))
        }
    }

    fn text() -> (String, String) {
        ("Subject".to_owned(), "Body".to_owned())
    }

    #[tokio::test]
    async fn a_mail_says_whether_it_went() {
        let lane = MailLane::default();
        let mail: Arc<dyn MailNow> = Arc::new(Good);
        assert!(lane.send(&mail, "ana".to_owned(), text()).await);
        assert!(!lane.send(&mail, "refused".to_owned(), text()).await);
        assert!(lane.send(&mail, "ana".to_owned(), text()).await);
    }

    /// The runtime of the test has one thread for blocking work, and it stays free.
    #[test]
    fn a_mail_server_that_answers_nothing_holds_no_thread_of_the_server() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        let (end, held) = std::sync::mpsc::channel();
        let mute = Arc::new(Mute(Mutex::new(held), AtomicUsize::new(0)));
        let lane = Arc::new(MailLane::default());
        runtime.block_on(async {
            let mut waiting = Vec::new();
            for _ in 0..100 {
                let (lane, mail) = (Arc::clone(&lane), Arc::clone(&mute) as Arc<dyn MailNow>);
                waiting.push(tokio::spawn(async move {
                    lane.send(&mail, "ana".to_owned(), text()).await
                }));
            }
            let served = tokio::task::spawn_blocking(|| 7).await;
            assert_eq!(served.unwrap(), 7);
            assert!(mute.1.load(Ordering::SeqCst) <= SENDERS);
            drop(end);
            // Every request has its answer, by the limit of the queue or by the server.
            for sent in waiting {
                assert!(!sent.await.unwrap());
            }
        });
    }
}
