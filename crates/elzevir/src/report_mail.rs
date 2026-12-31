// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages with the result of a report (docs/specs/operations/reports.md, "Delivery of a
//! report"), through the mail server of the notices and from its sender.

use elzevir_app::notices::MailNowError;
use elzevir_app::reports::delivery::{ReportMail, ReportMessage};
use lettre::Message;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, MultiPart, SinglePart};

use crate::logging::{self, Event};
use crate::notice_mail::{MailSettings, new_message};

/// The library's mail server, when it has one.
pub(crate) struct ReportMailer {
    settings: MailSettings,
    /// The instance named in the log.
    instance: String,
}

impl ReportMailer {
    pub(crate) fn of(loaded: &crate::config::Loaded, instance: &str) -> Option<Self> {
        Some(Self::new(loaded.mail.clone()?, instance))
    }

    pub(crate) fn new(settings: MailSettings, instance: &str) -> Self {
        Self {
            settings,
            instance: instance.to_owned(),
        }
    }

    fn message(&self, message: &ReportMessage) -> Result<Message, String> {
        let to = (message.to.parse())
            .map_err(|error: lettre::address::AddressError| error.to_string())?;
        let mut builder = new_message(&self.settings.from, None)
            .to(to)
            .subject(message.subject.as_str());
        if let Some(reply_to) = &self.settings.reply_to {
            builder = builder.reply_to(reply_to.clone());
        }
        let built = match &message.file {
            None => builder
                .header(ContentType::TEXT_PLAIN)
                .body(message.body.clone()),
            Some(file) => {
                let kind = ContentType::parse(file.media_type).map_err(|e| e.to_string())?;
                let attached = Attachment::new(file.name.clone()).body(file.bytes.clone(), kind);
                builder.multipart(
                    MultiPart::mixed()
                        .singlepart(SinglePart::plain(message.body.clone()))
                        .singlepart(attached),
                )
            }
        };
        built.map_err(|error| error.to_string())
    }
}

impl ReportMail for ReportMailer {
    fn send_report(&self, message: &ReportMessage) -> Result<(), MailNowError> {
        let sent = self.message(message).and_then(|message| {
            let transport = self.settings.transport().map_err(|e| e.to_string())?;
            (self.settings.send(&transport, &message)).map_err(|e| e.to_string())
        });
        sent.map_err(|reason: String| {
            logging::emit(&self.instance, Event::ReportMailFailed);
            MailNowError(reason)
        })
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::reports::delivery::MailFile;

    use super::*;
    use crate::notice_mail::tests::{mail_server, settings};

    fn sent(file: Option<MailFile>) -> String {
        let (port, server) = mail_server(false);
        let mailer = ReportMailer {
            settings: settings(port),
            instance: "test".to_owned(),
        };
        let message = ReportMessage {
            to: "ana@example.org".to_owned(),
            subject: "Acervo por filial · 15/03/2024".to_owned(),
            body: "The report ran.".to_owned(),
            file,
        };
        mailer.send_report(&message).unwrap();
        let refused = ReportMessage {
            to: "not an address".to_owned(),
            ..message
        };
        assert!(mailer.send_report(&refused).is_err());
        server.join().unwrap()
    }

    #[test]
    fn a_result_goes_as_a_file_of_the_message() {
        let seen = sent(Some(MailFile {
            name: "Acervo.csv".to_owned(),
            media_type: "text/csv; charset=utf-8",
            bytes: b"Filial;Exemplares\r\nLeste;3\r\n".to_vec(),
        }));
        for part in [
            "To: ana@example.org",
            "multipart/mixed",
            "The report ran.",
            "Content-Disposition: attachment; filename=\"Acervo.csv\"",
            "text/csv",
            "Leste;3",
        ] {
            assert!(seen.contains(part), "{part} in {seen}");
        }
    }

    #[test]
    fn a_message_without_a_file_is_plain_text() {
        let seen = sent(None);
        assert!(seen.contains("Content-Type: text/plain"), "{seen}");
        assert!(!seen.contains("multipart"), "{seen}");
    }
}
