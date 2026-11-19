use serde_json::Value;

use crate::{
    failure::{FailureContext, publish_retry_or_dlq},
    gateway::GatewayEvent,
    status::{PipelineStage, PipelineStatus, publish_status, try_publish_failed_status},
    topics::Topics,
    transport::Transport,
};

pub mod read_model;
pub mod status;
pub mod write_model;

// Log target of every handler log line
const LOG_TARGET: &str = "JobsSub";

// Publishes one pipeline status with details to the status topic and waits for the gateway
pub(crate) async fn report(
    transport: &Transport,
    topics: &Topics,
    correlation_id: &str,
    stage: PipelineStage,
    status: PipelineStatus,
    details: &Value,
) -> Result<(), String> {
    publish_status(
        transport,
        &topics.status,
        correlation_id,
        stage,
        status,
        Some(details),
    )
    .await
}

// Reads the correlation id of a payload before validation, so a bad event can still be retried
// The id is lent from the payload, nothing is copied
pub(crate) fn raw_correlation_id(payload: &Value) -> Option<&str> {
    payload.get("correlationId").and_then(Value::as_str)
}

// Everything the failure path of a write-model or read-model event needs, every field is borrowed
pub(crate) struct StageFailure<'a> {
    // Name of the stage in log lines
    pub stage: &'static str,

    // The event that failed
    pub event: &'a GatewayEvent,

    // Correlation id when it could be read
    pub correlation_id: Option<&'a str>,

    // Why the event failed, without mail content or SQL text
    pub reason: &'a str,

    // Text of the FAILED status
    pub message: &'static str,

    // Topic of the stage, retries go back here
    pub stage_topic: &'a str,

    // Dead letter topic of the stage
    pub dlq_topic: &'a str,

    // Topic of the status events
    pub status_topic: &'a str,

    // Retry count of the delivery that failed
    pub retry_count: u32,
}

// Failure path of SPEC section 8.2: FAILED status, retry or dead letter, ACK only after that publish worked
pub(crate) async fn handle_stage_failure(failure: StageFailure<'_>) {
    let StageFailure {
        stage,
        event,
        correlation_id,
        reason,
        message,
        stage_topic,
        dlq_topic,
        status_topic,
        retry_count,
    } = failure;

    // Without a readable correlation id there is nothing to retry or acknowledge
    let Some(correlation_id) = correlation_id else {
        tracing::error!(
            target: LOG_TARGET,
            "{stage} failed without correlationId, not acknowledged: {reason}"
        );

        return;
    };

    tracing::error!(
        target: LOG_TARGET,
        "{stage} failed correlationId={correlation_id}: {reason}"
    );

    try_publish_failed_status(
        &event.transport,
        status_topic,
        correlation_id,
        message,
        reason,
    )
    .await;

    let published = publish_retry_or_dlq(FailureContext {
        transport: &event.transport,
        stage_topic,
        dlq_topic,
        payload: &event.payload,
        correlation_id,
        current_retry_count: retry_count,
        failure_reason: reason,
        original_partition: event.meta.partition,
        original_offset: event.meta.offset.as_deref(),
    })
    .await;

    // A failed retry or dead letter publish means no ACK, so the message is delivered again
    if let Err(error) = published {
        tracing::error!(
            target: LOG_TARGET,
            "{stage} retry or dead letter publish failed correlationId={correlation_id}: {error}"
        );

        return;
    }

    if let Err(error) = event.transport.send_processed(correlation_id) {
        tracing::error!(
            target: LOG_TARGET,
            "{stage} ACK failed correlationId={correlation_id}: {error}"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use serde_json::json;
    use tokio::sync::mpsc;

    use super::*;
    use crate::gateway::EventMeta;

    // Frames the stub gateway received
    type Frames = Arc<Mutex<Vec<Value>>>;

    // Builds a transport with a stub gateway that records every frame and answers every publish
    fn stub(fail: bool) -> (Arc<Transport>, Frames) {
        let (outbound, mut queue) = mpsc::unbounded_channel::<String>();
        let transport = Arc::new(Transport::new(outbound));
        let frames: Frames = Arc::new(Mutex::new(Vec::new()));

        let task_transport = Arc::clone(&transport);
        let task_frames = Arc::clone(&frames);

        tokio::spawn(async move {
            while let Some(text) = queue.recv().await {
                let Ok(frame) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };

                task_frames
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(frame.clone());

                if frame["type"] != "publish" {
                    continue;
                }

                let reply = if fail {
                    json!({ "type": "error", "requestId": frame["requestId"], "reason": "gateway said no" })
                } else {
                    json!({ "type": "published", "requestId": frame["requestId"] })
                };

                task_transport.handle_control(&reply);
            }
        });

        (transport, frames)
    }

    // An event of the write topic with a partition and an offset
    fn event(transport: Arc<Transport>) -> GatewayEvent {
        GatewayEvent {
            topic: "t-write".to_string(),
            payload: json!({ "correlationId": "c1", "records": ["x"] }),
            meta: EventMeta {
                headers: HashMap::new(),
                partition: Some(2),
                offset: Some("99".to_string()),
            },
            transport,
        }
    }

    // A failure of the write stage with the given retry count
    fn failure<'a>(
        event: &'a GatewayEvent,
        correlation_id: Option<&'a str>,
        retry_count: u32,
    ) -> StageFailure<'a> {
        StageFailure {
            stage: "write-model",
            event,
            correlation_id,
            reason: "boom",
            message: "Write-model processing failed",
            stage_topic: "t-write",
            dlq_topic: "t-write-dlq",
            status_topic: "t-status",
            retry_count,
        }
    }

    // One label per recorded frame: the topic of a publish, otherwise the frame type
    fn labels(frames: &Frames) -> Vec<String> {
        frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|frame| match frame["type"].as_str() {
                Some("publish") => frame["topic"].as_str().unwrap_or_default().to_string(),
                Some(other) => other.to_string(),
                None => String::new(),
            })
            .collect()
    }

    // The recorded frame at the position
    fn frame_at(frames: &Frames, index: usize) -> Value {
        frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(index)
            .cloned()
            .unwrap_or(Value::Null)
    }

    // Gives the stub gateway time to read the frames that wait for no answer, such as the ACK
    async fn settle() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // A first failure sends a FAILED status, a retry to the same topic and then the ACK
    #[tokio::test]
    async fn failure_publishes_status_then_retry_then_ack() {
        let (transport, frames) = stub(false);
        let event = event(transport);

        handle_stage_failure(failure(&event, Some("c1"), 0)).await;
        settle().await;

        assert_eq!(labels(&frames), ["t-status", "t-write", "processed"]);

        let status = frame_at(&frames, 0);

        assert_eq!(status["key"], "c1");
        assert_eq!(status["value"]["stage"], "FAILED");
        assert_eq!(
            status["value"]["details"],
            json!({ "message": "Write-model processing failed", "error": "boom" })
        );
        assert_eq!(frame_at(&frames, 2)["correlationId"], "c1");
    }

    // A message that used up its retries goes to the dead letter topic before the ACK
    #[tokio::test]
    async fn failure_at_the_maximum_goes_to_the_dead_letter_topic() {
        let (transport, frames) = stub(false);
        let event = event(transport);

        handle_stage_failure(failure(&event, Some("c1"), 3)).await;
        settle().await;

        assert_eq!(labels(&frames), ["t-status", "t-write-dlq", "processed"]);
    }

    // When the retry cannot be published there is no ACK, so the gateway delivers the message again
    #[tokio::test]
    async fn failed_retry_publish_sends_no_ack() {
        let (transport, frames) = stub(true);
        let event = event(transport);

        handle_stage_failure(failure(&event, Some("c1"), 0)).await;
        settle().await;

        assert_eq!(labels(&frames), ["t-status", "t-write"]);
    }

    // Without a readable correlation id nothing is published and nothing is acknowledged
    #[tokio::test]
    async fn failure_without_correlation_id_does_nothing() {
        let (transport, frames) = stub(false);
        let event = event(transport);

        handle_stage_failure(failure(&event, None, 0)).await;
        settle().await;

        assert!(labels(&frames).is_empty());
    }

    // The correlation id is read from the payload without copying it
    #[test]
    fn raw_correlation_id_reads_only_text_ids() {
        assert_eq!(
            raw_correlation_id(&json!({ "correlationId": "c1" })),
            Some("c1")
        );
        assert_eq!(raw_correlation_id(&json!({ "correlationId": 5 })), None);
        assert_eq!(raw_correlation_id(&json!({})), None);
        assert_eq!(raw_correlation_id(&json!("text")), None);
    }
}
