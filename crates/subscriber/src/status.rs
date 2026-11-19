use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    event::{describe_shape, is_uuid_v7},
    text::truncate_chars,
    transport::{PublishRequest, Transport},
};

// Longest error text stored in the details of a failed status (SPEC section 8.5)
const MAX_ERROR_LENGTH: usize = 500;

// Pipeline stage a status event reports on (SPEC section 6)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PipelineStage {
    // The subscriber received the event
    Received,

    // The Azure write started
    AzureWriteStarted,

    // The Azure write finished
    AzureWriteSucceeded,

    // The PostgreSQL read model started
    ReadModelStarted,

    // The PostgreSQL read model finished
    ReadModelSucceeded,

    // The whole pipeline finished
    Completed,

    // A stage failed
    Failed,
}

impl PipelineStage {
    // The name sent in events and stored in the database, such as AZURE_WRITE_STARTED
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Received => "RECEIVED",
            Self::AzureWriteStarted => "AZURE_WRITE_STARTED",
            Self::AzureWriteSucceeded => "AZURE_WRITE_SUCCEEDED",
            Self::ReadModelStarted => "READ_MODEL_STARTED",
            Self::ReadModelSucceeded => "READ_MODEL_SUCCEEDED",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
        }
    }
}

// Outcome a status event reports (SPEC section 6)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PipelineStatus {
    // The stage started
    Started,

    // The stage finished successfully
    Succeeded,

    // The stage failed
    Failed,
}

impl PipelineStatus {
    // The name sent in events and stored in the database, such as SUCCEEDED
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Started => "STARTED",
            Self::Succeeded => "SUCCEEDED",
            Self::Failed => "FAILED",
        }
    }
}

// A status event as consumed from the status topic (SPEC section 6)
// Its texts are borrowed from the payload, so it lives no longer than the payload
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEvent<'a> {
    // UUIDv7 of this status event
    pub event_id: &'a str,

    // UUIDv7 of the chunk the status belongs to
    pub correlation_id: &'a str,

    // Stage that reports
    pub stage: PipelineStage,

    // Outcome of the stage
    pub status: PipelineStatus,

    // ISO timestamp of the status
    pub timestamp: &'a str,

    // Sequence number, the database assigns it so it is normally null
    #[serde(default)]
    pub sequence: Option<f64>,

    // Optional object with extra information
    #[serde(default)]
    pub details: Option<Value>,
}

impl<'a> StatusEvent<'a> {
    // Validates a payload and returns the status event, the error never contains mail content
    pub fn parse(payload: &'a Value) -> Result<Self, String> {
        let event = Self::deserialize(payload)
            .map_err(|error| format!("invalid status event: {}", describe_shape(&error)))?;

        if !is_uuid_v7(event.event_id) {
            return Err("invalid status event: eventId must be a uuid v7".to_string());
        }

        if !is_uuid_v7(event.correlation_id) {
            return Err("invalid status event: correlationId must be a uuid v7".to_string());
        }

        if event.timestamp.chars().count() < 10 {
            return Err("invalid status event: timestamp is too short".to_string());
        }

        if event
            .details
            .as_ref()
            .is_some_and(|details| !details.is_object())
        {
            return Err("invalid status event: details must be an object".to_string());
        }

        Ok(event)
    }
}

// The status event as it goes to the status topic, every text is borrowed
// Serializing it writes straight into the frame, no json tree is built
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusValue<'a, D: ?Sized> {
    // UUIDv7 of this status event, the idempotency key
    event_id: &'a str,

    // UUIDv7 of the chunk the status belongs to
    correlation_id: &'a str,

    // Stage that reports
    stage: PipelineStage,

    // Outcome of the stage
    status: PipelineStatus,

    // When the stage happened, UTC with milliseconds
    timestamp: &'a str,

    // Always null here, the database assigns the sequence
    sequence: Option<u32>,

    // Extra information, left out when there is none
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a D>,
}

// Publishes one status event to the status topic and waits for the gateway to confirm it
// The details are any value that serializes, so a caller can pass a json! it already has or a struct
pub async fn publish_status<D: Serialize + ?Sized>(
    transport: &Transport,
    status_topic: &str,
    correlation_id: &str,
    stage: PipelineStage,
    status: PipelineStatus,
    details: Option<&D>,
) -> Result<(), String> {
    let event_id = Uuid::now_v7().to_string();
    let timestamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);

    transport
        .publish(PublishRequest {
            topic: status_topic,
            key: Some(correlation_id),
            value: &StatusValue {
                event_id: &event_id,
                correlation_id,
                stage,
                status,
                timestamp: &timestamp,
                sequence: None,
                details,
            },
            headers: &[],
        })
        .await
}

// The details of a FAILED status, borrowed from the caller
#[derive(Serialize)]
struct FailedDetails<'a> {
    // What failed, in words
    message: &'a str,

    // Why it failed, cut to the longest allowed text
    error: &'a str,
}

// Publishes a FAILED status for a failure and only logs when that publish fails too (SPEC section 8.5)
pub async fn try_publish_failed_status(
    transport: &Transport,
    status_topic: &str,
    correlation_id: &str,
    message: &str,
    error: &str,
) {
    let details = FailedDetails {
        message,
        error: truncate_chars(error, MAX_ERROR_LENGTH),
    };

    if let Err(publish_error) = publish_status(
        transport,
        status_topic,
        correlation_id,
        PipelineStage::Failed,
        PipelineStatus::Failed,
        Some(&details),
    )
    .await
    {
        tracing::error!(
            target: "JobsSub",
            "failed to publish FAILED status correlationId={correlation_id}: {publish_error}"
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // UUIDv7 ids used by the tests
    const EVENT_ID: &str = "0190a3c0-7b1e-7000-8000-000000000002";
    const CORRELATION_ID: &str = "0190a3c0-7b1e-7000-8000-000000000001";

    // A valid status payload
    fn valid() -> Value {
        json!({
            "eventId": EVENT_ID,
            "correlationId": CORRELATION_ID,
            "stage": "AZURE_WRITE_STARTED",
            "status": "STARTED",
            "timestamp": "2026-11-08T10:00:00.000Z",
            "sequence": null,
        })
    }

    // Parses the payload and returns the error text, panics when it is valid
    fn error_of(payload: &Value) -> String {
        match StatusEvent::parse(payload) {
            Ok(_) => panic!("payload should be invalid"),
            Err(error) => error,
        }
    }

    // A valid payload parses
    #[test]
    fn parses_a_valid_status_event() {
        let payload = valid();

        let Ok(event) = StatusEvent::parse(&payload) else {
            panic!("valid status rejected");
        };

        assert_eq!(event.stage, PipelineStage::AzureWriteStarted);
        assert_eq!(event.status, PipelineStatus::Started);
        assert_eq!(event.sequence, None);
        assert!(event.details.is_none());
    }

    // The sequence may be a number and details an object
    #[test]
    fn accepts_a_sequence_and_details_object() {
        let mut payload = valid();
        payload["sequence"] = json!(12);
        payload["details"] = json!({ "message": "ok" });

        let Ok(event) = StatusEvent::parse(&payload) else {
            panic!("status rejected");
        };

        assert_eq!(event.sequence, Some(12.0));
        assert!(event.details.is_some());
    }

    // Ids must be UUIDv7
    #[test]
    fn rejects_ids_that_are_not_uuid_v7() {
        let mut payload = valid();
        payload["eventId"] = json!("550e8400-e29b-41d4-a716-446655440000");

        assert!(error_of(&payload).contains("eventId"));

        let mut payload = valid();
        payload["correlationId"] = json!("nope");

        assert!(error_of(&payload).contains("correlationId"));
    }

    // A short timestamp and non-object details are rejected
    #[test]
    fn rejects_short_timestamp_and_non_object_details() {
        let mut payload = valid();
        payload["timestamp"] = json!("2026-11-0");

        assert!(error_of(&payload).contains("timestamp"));

        let mut payload = valid();
        payload["details"] = json!("text");

        assert!(error_of(&payload).contains("details"));
    }

    // An unknown stage or status is rejected
    #[test]
    fn rejects_unknown_stage_and_status() {
        let mut payload = valid();
        payload["stage"] = json!("NOPE");

        assert!(error_of(&payload).contains("unknown variant"));

        let mut payload = valid();
        payload["status"] = json!("NOPE");

        assert!(error_of(&payload).contains("unknown variant"));
    }

    // The enums serialize to the screaming snake case names of the contract
    #[test]
    fn enums_serialize_as_contract_names() {
        let stages = [
            (PipelineStage::Received, "RECEIVED"),
            (PipelineStage::AzureWriteStarted, "AZURE_WRITE_STARTED"),
            (PipelineStage::AzureWriteSucceeded, "AZURE_WRITE_SUCCEEDED"),
            (PipelineStage::ReadModelStarted, "READ_MODEL_STARTED"),
            (PipelineStage::ReadModelSucceeded, "READ_MODEL_SUCCEEDED"),
            (PipelineStage::Completed, "COMPLETED"),
            (PipelineStage::Failed, "FAILED"),
        ];

        for (stage, name) in stages {
            assert_eq!(json!(stage), name);
        }

        assert_eq!(json!(PipelineStatus::Started), "STARTED");
        assert_eq!(json!(PipelineStatus::Succeeded), "SUCCEEDED");
        assert_eq!(json!(PipelineStatus::Failed), "FAILED");
    }

    // The text names match the serialized names, so the database stores what the events carry
    #[test]
    fn text_names_match_the_serialized_names() {
        let stages = [
            PipelineStage::Received,
            PipelineStage::AzureWriteStarted,
            PipelineStage::AzureWriteSucceeded,
            PipelineStage::ReadModelStarted,
            PipelineStage::ReadModelSucceeded,
            PipelineStage::Completed,
            PipelineStage::Failed,
        ];

        for stage in stages {
            assert_eq!(json!(stage), json!(stage.as_str()));
        }

        let statuses = [
            PipelineStatus::Started,
            PipelineStatus::Succeeded,
            PipelineStatus::Failed,
        ];

        for status in statuses {
            assert_eq!(json!(status), json!(status.as_str()));
        }
    }

    // The status event writes every field with the names of the contract and a null sequence
    #[test]
    fn status_value_serializes_with_contract_names() {
        let value = json!(StatusValue {
            event_id: "e1",
            correlation_id: "c1",
            stage: PipelineStage::AzureWriteStarted,
            status: PipelineStatus::Started,
            timestamp: "2026-11-18T10:00:00.000Z",
            sequence: None,
            details: Some(&json!({ "recordCount": 2 })),
        });

        assert_eq!(
            value,
            json!({
                "eventId": "e1",
                "correlationId": "c1",
                "stage": "AZURE_WRITE_STARTED",
                "status": "STARTED",
                "timestamp": "2026-11-18T10:00:00.000Z",
                "sequence": null,
                "details": { "recordCount": 2 },
            })
        );
    }

    // Details are left out of the event when there are none
    #[test]
    fn status_value_leaves_out_missing_details() {
        let value = json!(StatusValue::<Value> {
            event_id: "e1",
            correlation_id: "c1",
            stage: PipelineStage::Received,
            status: PipelineStatus::Succeeded,
            timestamp: "2026-11-18T10:00:00.000Z",
            sequence: None,
            details: None,
        });

        assert!(value.get("details").is_none());
    }
}
