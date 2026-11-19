use super::LOG_TARGET;
use crate::{gateway::GatewayEvent, postgres::apply_status, status::StatusEvent};

// Saves the status and acknowledges the event, any error returned here means no ACK
async fn apply_and_ack(event: &GatewayEvent, status_event: &StatusEvent<'_>) -> Result<(), String> {
    let applied = apply_status(
        status_event.event_id,
        status_event.correlation_id,
        status_event.stage.as_str(),
        status_event.status.as_str(),
        status_event.timestamp,
        status_event.details.as_ref(),
    )
    .await?;

    event
        .transport
        .send_processed(status_event.correlation_id)?;

    tracing::info!(
        target: LOG_TARGET,
        "status ok eventId={} correlationId={} stage={} sequence={} replayed={}",
        status_event.event_id,
        status_event.correlation_id,
        status_event.stage.as_str(),
        applied.assigned_sequence,
        applied.replayed
    );

    Ok(())
}

// Handles one event of the status topic (SPEC section 8.2), it only saves pipeline state and history
//
// The event id from the payload is the idempotency key. A failure sends no ACK and
// publishes no retry or dead letter, so the gateway and Kafka deliver the event again.
pub async fn handle_status_event(event: GatewayEvent) {
    let status_event = match StatusEvent::parse(&event.payload) {
        Ok(status_event) => status_event,
        Err(error) => {
            tracing::error!(
                target: LOG_TARGET,
                "status failed, not acknowledged eventId=? correlationId=?: {error}"
            );

            return;
        }
    };

    // Both ids are lent from the payload, so the failure log names them without copies
    if let Err(error) = apply_and_ack(&event, &status_event).await {
        tracing::error!(
            target: LOG_TARGET,
            "status failed, not acknowledged eventId={} correlationId={}: {error}",
            status_event.event_id,
            status_event.correlation_id
        );
    }
}
