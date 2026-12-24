// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversation of one institution with its provider (docs/specs/interface/assistant.md,
//! section 4): joins the dialogue of `elzevir-ai` with the audit of the store.

use std::sync::Arc;

use elzevir_ai::provider::{
    Usage,
    dialogue::{Dialogue, Setup, Step as ProviderStep},
    tools::{Tool as ProviderTool, ToolOutput},
    transport::{HttpsProvider, Progress as ProviderProgress},
    valid_model,
};
use elzevir_app::{
    ai_center::AiLimits,
    ai_control::{AiCause, AiFailure, Waiting},
    assistant::{
        Call, ModelDialogue, Output, Progress, STEP_TOKENS, Step, StepFailure, Stepped,
        audit::TurnEvent,
        host::{AssistantHost, Destination, TurnEnd, TurnRefusal},
        instructions,
        tools::Tool,
    },
    capture_usage::{Profile, ReportedUsage},
    commands::WriteRefusal,
    staff::StaffId,
};
use elzevir_store::{CommandFailed, ElzevirStore, StoreError};

use crate::{
    ai_center::{Provider, failure},
    capture_provider::Quota,
};

/// The conversation model in service.
pub struct Host {
    client: HttpsProvider,
    provider: Arc<dyn Provider>,
    destination: Destination,
    patrons: bool,
    profile: Profile,
    store: Arc<ElzevirStore>,
    scope: [u8; 16],
    quota: Quota,
}

impl Host {
    /// Joins an approved client with the model chosen for the conversation, and whether the
    /// library accepts questions about `patrons`, from a blocking context.
    ///
    /// # Errors
    /// When the institution's binding cannot be read.
    pub fn new(
        (client, provider): (HttpsProvider, Arc<dyn Provider>),
        (destination, patrons): (Destination, bool),
        store: Arc<ElzevirStore>,
        quota: Quota,
    ) -> Result<Self, StoreError> {
        let scope = store.capture_institution()?;
        Ok(Self {
            client,
            provider,
            profile: Profile::new(&destination.provider, &destination.model),
            destination,
            patrons,
            store,
            scope,
            quota,
        })
    }
}

impl AssistantHost for Host {
    fn destination(&self) -> Destination {
        self.destination.clone()
    }

    fn patrons(&self) -> bool {
        self.patrons
    }

    fn dialogue(&self) -> Result<Box<dyn ModelDialogue>, TurnRefusal> {
        let model = self.destination.model.clone();
        if !valid_model(&model) {
            return Err(TurnRefusal::Unavailable);
        }
        let tools = Tool::offered(self.patrons).map(|tool| {
            let offer = tool.offer();
            ProviderTool::new(offer.name, offer.description, offer.schema)
        });
        let setup = Setup {
            model,
            instructions: instructions(self.patrons),
            tools: tools
                .collect::<Result<_, _>>()
                .map_err(|_| TurnRefusal::Unavailable)?,
            output_tokens: STEP_TOKENS,
        };
        let dialogue =
            Dialogue::new(self.client.protocol(), setup).map_err(|_| TurnRefusal::Unavailable)?;
        Ok(Box::new(Talk {
            client: self.client.clone(),
            provider: Arc::clone(&self.provider),
            dialogue,
        }))
    }

    fn authorize(&self, actor: StaffId) -> Result<i64, TurnRefusal> {
        let mut allowance = self
            .quota
            .allowance(&self.store)
            .map_err(|_| TurnRefusal::Unavailable)?;
        let own_key = self.destination.own_key;
        if own_key {
            // The limits hold the bill of the library, and this one is the person's.
            allowance.limits = AiLimits::default();
        }
        let event = TurnEvent::Authorized {
            profile: self.profile.clone(),
            own_key,
            allowance,
        };
        self.store
            .audit_turn(actor, self.scope, event)
            .map_err(|error| refusal(&error))
    }

    fn finish(&self, actor: StaffId, authorization: i64, end: TurnEnd) -> Result<(), TurnRefusal> {
        let event = TurnEvent::Finished {
            authorization,
            outcome: end.outcome,
            tools: end.tools,
            usage: end.usage,
        };
        self.store
            .audit_turn(actor, self.scope, event)
            .map(|_| ())
            .map_err(|error| refusal(&error))
    }
}

fn refusal(error: &CommandFailed<WriteRefusal>) -> TurnRefusal {
    match error {
        CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(reached)) => {
            TurnRefusal::DailyLimit(*reached)
        }
        CommandFailed::Rejected(WriteRefusal::NotPermitted(_)) => TurnRefusal::NotPermitted,
        _ => TurnRefusal::Unavailable,
    }
}

/// A dialogue and the client that carries it.
struct Talk {
    client: HttpsProvider,
    provider: Arc<dyn Provider>,
    dialogue: Dialogue,
}

impl ModelDialogue for Talk {
    fn ask(&mut self, question: &str) -> Result<(), StepFailure> {
        self.dialogue.discard_turn();
        self.dialogue.ask(question).map_err(|_| unsent())
    }

    fn step<'a>(
        &'a mut self,
        hear: &'a mut (dyn FnMut(Progress<'_>) + Send),
    ) -> Waiting<'a, Result<Stepped, StepFailure>> {
        Box::pin(async move {
            let mut on_progress = |one: ProviderProgress<'_>| {
                hear(match one {
                    ProviderProgress::Waiting => Progress::Queued,
                    ProviderProgress::Sending => Progress::Thinking,
                    ProviderProgress::Text(piece) => Progress::Text(piece),
                });
            };
            let step = self
                .provider
                .converse(&self.client, &mut self.dialogue, &mut on_progress)
                .await
                .map_err(|error| StepFailure {
                    failure: failure(error),
                    nothing_sent: error.nothing_sent(),
                })?;
            Ok(match step {
                ProviderStep::Answer { text, usage } => Stepped {
                    step: Step::Answer(text),
                    usage: usage.map(counters),
                },
                // What the model says beside its calls is a note to itself.
                ProviderStep::Calls { calls, usage, .. } => Stepped {
                    step: Step::Calls(
                        calls
                            .into_iter()
                            .map(|call| Call {
                                id: call.id,
                                name: call.name,
                                arguments: call.arguments,
                            })
                            .collect(),
                    ),
                    usage: usage.map(counters),
                },
            })
        })
    }

    fn give(&mut self, outputs: Vec<Output>) -> Result<(), StepFailure> {
        let outputs = outputs
            .into_iter()
            .map(|output| ToolOutput {
                call: output.call,
                content: output.content,
                failed: output.refused,
            })
            .collect();
        self.dialogue.answer_calls(outputs).map_err(|_| unsent())
    }

    fn close_turn(&mut self, keep: usize) {
        self.dialogue.discard_turn();
        // Only an open turn refuses this, and there is none.
        self.dialogue.keep_last(keep).ok();
    }
}

/// Something of this server did not fit the dialogue, so nothing left.
fn unsent() -> StepFailure {
    StepFailure {
        failure: AiFailure {
            cause: AiCause::Server,
            detail: "dialogue refused".to_owned(),
        },
        nothing_sent: true,
    }
}

fn counters(usage: Usage) -> ReportedUsage {
    ReportedUsage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_creation_input_tokens: usage.cache_creation_input_tokens,
        cache_read_input_tokens: usage.cache_read_input_tokens,
    }
}
