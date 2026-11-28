/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use std::sync::Mutex;

use cf_core::config::{MailConfig, MailTransport, SmtpTls};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncFileTransport, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};

mod send_mail_job;

#[cfg(test)]
mod tests;

pub use send_mail_job::SendMailJob;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
    pub to_name: String,
    pub to_email: String,
    pub bcc_sender: bool,
    pub subject: String,
    pub text: String,
    pub html: String,
}

#[derive(Debug)]
enum Transport {
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
    File(AsyncFileTransport<Tokio1Executor>),
    Memory(Mutex<Vec<Mail>>),
}

#[derive(Debug)]
pub struct Outbox {
    sender: String,
    transport: Transport,
}

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("invalid address: {0}")]
    Address(#[from] lettre::address::AddressError),
    #[error("invalid mail: {0}")]
    Build(#[from] lettre::error::Error),
    #[error("smtp: {0}")]
    Smtp(#[from] lettre::transport::smtp::Error),
    #[error("file: {0}")]
    File(#[from] lettre::transport::file::Error),
}

impl MailError {
    pub fn is_permanent(&self) -> bool {
        match self {
            Self::Address(_) | Self::Build(_) => true,
            Self::Smtp(error) => error.is_permanent(),
            Self::File(_) => false,
        }
    }
}

pub fn compose(sender: &str, mail: &Mail) -> Result<Message, MailError> {
    let from: Mailbox = Mailbox::new(Some("SELFHTML Forum".to_owned()), sender.parse()?);
    let to = Mailbox::new(Some(mail.to_name.clone()), mail.to_email.parse()?);
    let mut builder = Message::builder().from(from.clone()).to(to).subject(&mail.subject);

    if mail.bcc_sender {
        builder = builder.bcc(from);
    }

    Ok(builder.multipart(MultiPart::alternative_plain_html(mail.text.clone(), mail.html.clone()))?)
}

impl Outbox {
    pub fn new(config: &MailConfig) -> Result<Self, MailError> {
        let transport = match &config.transport {
            MailTransport::Smtp(smtp) => {
                let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.server)
                    .port(smtp.port)
                    .tls(match smtp.tls {
                        SmtpTls::StartTls => Tls::Required(TlsParameters::new(smtp.server.clone())?),
                        SmtpTls::Tls => Tls::Wrapper(TlsParameters::new(smtp.server.clone())?),
                        SmtpTls::None => Tls::None,
                    });

                if let Some(user) = &smtp.username {
                    builder =
                        builder.credentials(Credentials::new(user.clone(), smtp.password.clone().unwrap_or_default()));
                }

                Transport::Smtp(builder.build())
            }

            MailTransport::File(dir) => {
                if let Err(error) = std::fs::create_dir_all(dir) {
                    tracing::warn!(%error, dir = %dir.display(), "Mail directory cannot be created");
                }

                Transport::File(AsyncFileTransport::new(dir))
            }

            MailTransport::Memory => Transport::Memory(Mutex::new(Vec::new())),
        };

        Ok(Self {
            sender: config.sender.clone(),
            transport,
        })
    }

    pub fn sender(&self) -> &str {
        &self.sender
    }

    pub async fn send(&self, mail: Mail) -> Result<(), MailError> {
        let message = compose(&self.sender, &mail)?;

        match &self.transport {
            Transport::Smtp(transport) => {
                transport.send(message).await?;
            }

            Transport::File(transport) => {
                transport.send(message).await?;
            }

            Transport::Memory(sent) => sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(mail),
        }

        Ok(())
    }

    pub fn sent(&self) -> Vec<Mail> {
        match &self.transport {
            Transport::Memory(sent) => sent.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(),
            _ => Vec::new(),
        }
    }
}
