use serde_json::json;

use super::{LOG_TARGET, StageFailure, handle_stage_failure, raw_correlation_id, report};
use crate::{
    azure::execute_write_model,
    event::{JobsEvent, with_azure_write},
    gateway::GatewayEvent,
    retry::get_retry_count,
    status::{PipelineStage, PipelineStatus},
    topics::Topics,
    transport::PublishRequest,
};

// Handles one event of the write-model topic (SPEC section 8.2)
//
// Success: RECEIVED, AZURE_WRITE_STARTED, Azure procedure, AZURE_WRITE_SUCCEEDED,
// publish to the read-model topic, then ACK.
// Failure: FAILED status (best effort), retry or dead letter, ACK only after that publish worked.
pub async fn handle_write_model_event(topics: &Topics, event: GatewayEvent) {
    let retry_count = get_retry_count(&event.meta.headers);

    // Known before validation so a bad event can still be retried or dead lettered
    let mut correlation_id = raw_correlation_id(&event.payload);

    let Err(reason) = process(topics, &event, retry_count, &mut correlation_id).await else {
        return;
    };

    handle_stage_failure(StageFailure {
        stage: "write-model",
        event: &event,
        correlation_id,
        reason: &reason,
        message: "Write-model processing failed",
        stage_topic: &topics.write,
        dlq_topic: &topics.write_dlq,
        status_topic: &topics.status,
        retry_count,
    })
    .await;
}

// Runs the success path, any error returned here goes to the failure path
// The correlation id lent from the payload is updated once the event is valid
async fn process<'a>(
    topics: &Topics,
    event: &'a GatewayEvent,
    retry_count: u32,
    correlation_id: &mut Option<&'a str>,
) -> Result<(), String> {
    let transport = &event.transport;

    // 1. Validate
    let parsed = JobsEvent::parse(&event.payload)?;

    *correlation_id = Some(parsed.correlation_id);

    let id = parsed.correlation_id;

    // 2. RECEIVED
    report(
        transport,
        topics,
        id,
        PipelineStage::Received,
        PipelineStatus::Succeeded,
        &json!({
            "message": "Valid write-model event accepted by subscriber",
            "sourceClientId": parsed.source_client_id,
            "recordCount": parsed.records.len(),
            "retryCount": retry_count,
        }),
    )
    .await?;

    // 3. AZURE_WRITE_STARTED
    report(
        transport,
        topics,
        id,
        PipelineStage::AzureWriteStarted,
        PipelineStatus::Started,
        &json!({
            "message": "Azure write-model starting",
            "procedure": parsed.job.write_model,
            "recordCount": parsed.records.len(),
        }),
    )
    .await?;

    // 4. Azure procedure, the name comes from the event and is never hardcoded
    let notes = execute_write_model(parsed.job.write_model, id, &parsed.records).await?;

    // 5. AZURE_WRITE_SUCCEEDED, a replay is a success
    report(
        transport,
        topics,
        id,
        PipelineStage::AzureWriteSucceeded,
        PipelineStatus::Succeeded,
        &json!({
            "message": if notes.replayed {
                "Azure write already completed (replay)"
            } else {
                "Azure write-model succeeded"
            },
            "rowsInserted": notes.rows_inserted,
            "replayed": notes.replayed,
        }),
    )
    .await?;

    // 6. Next stage, the same event plus the Azure id range goes to the read-model topic
    // The payload is lent and written straight into the frame, nothing is copied and it stays as it came
    let next_event = with_azure_write(&event.payload, notes.azure_write())?;

    transport
        .publish(PublishRequest {
            topic: &topics.read,
            key: Some(id),
            value: &next_event,
            headers: &[],
        })
        .await?;

    // 7. ACK only after the read-model publish succeeded
    transport.send_processed(id)?;

    tracing::info!(
        target: LOG_TARGET,
        "write-model ok correlationId={id} replayed={}",
        notes.replayed
    );

    Ok(())
}
