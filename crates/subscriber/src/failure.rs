use serde_json::Value;

use crate::{
    retry::{
        HEADER_CORRELATION_ID, HEADER_FAILURE_REASON, HEADER_ORIGINAL_OFFSET,
        HEADER_ORIGINAL_PARTITION, HEADER_ORIGINAL_TOPIC, RETRY_COUNT_HEADER, should_dlq,
    },
    text::truncate_chars,
    transport::{PublishRequest, Transport},
};

// Longest failure reason put into the dead letter header (SPEC section 8.3)
const MAX_REASON_LENGTH: usize = 500;

// What was done with a failed message
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureAction {
    // Republished to the same topic with the retry count raised
    Retry,

    // Published to the dead letter topic
    DeadLetter,
}

// Everything needed to retry a failed message or send it to the dead letter topic, every field is borrowed
pub struct FailureContext<'a> {
    // Transport that publishes
    pub transport: &'a Transport,

    // Topic the message came from, retries go back here
    pub stage_topic: &'a str,

    // Dead letter topic of the stage
    pub dlq_topic: &'a str,

    // The original payload, republished unchanged
    pub payload: &'a Value,

    // Correlation id, used as the message key
    pub correlation_id: &'a str,

    // Retry count of the delivery that failed
    pub current_retry_count: u32,

    // Why the delivery failed, the caller keeps mail content and SQL out of it
    pub failure_reason: &'a str,

    // Partition the message came from
    pub original_partition: Option<i64>,

    // Offset the message came from
    pub original_offset: Option<&'a str>,
}

// Retries the message while it has retries left, otherwise sends it to the dead letter topic (SPEC section 8.3)
pub async fn publish_retry_or_dlq(ctx: FailureContext<'_>) -> Result<FailureAction, String> {
    let reason = truncate_chars(ctx.failure_reason, MAX_REASON_LENGTH);

    if !should_dlq(ctx.current_retry_count) {
        let next = ctx.current_retry_count + 1;
        let next_text = next.to_string();

        tracing::warn!(
            target: "JobsSub",
            "retry correlationId={} attempt={next} topic={}",
            ctx.correlation_id,
            ctx.stage_topic
        );

        ctx.transport
            .publish(PublishRequest {
                topic: ctx.stage_topic,
                key: Some(ctx.correlation_id),
                value: ctx.payload,
                headers: &[(RETRY_COUNT_HEADER, next_text.as_str())],
            })
            .await?;

        return Ok(FailureAction::Retry);
    }

    let retry_text = ctx.current_retry_count.to_string();
    let partition_text = ctx
        .original_partition
        .map(|partition| partition.to_string());

    let mut headers = vec![
        (RETRY_COUNT_HEADER, retry_text.as_str()),
        (HEADER_ORIGINAL_TOPIC, ctx.stage_topic),
        (HEADER_CORRELATION_ID, ctx.correlation_id),
        (HEADER_FAILURE_REASON, reason),
    ];

    if let Some(partition) = partition_text.as_deref() {
        headers.push((HEADER_ORIGINAL_PARTITION, partition));
    }

    if let Some(offset) = ctx.original_offset.filter(|offset| !offset.is_empty()) {
        headers.push((HEADER_ORIGINAL_OFFSET, offset));
    }

    tracing::error!(
        target: "JobsSub",
        "dead letter correlationId={} retries={} topic={}",
        ctx.correlation_id,
        ctx.current_retry_count,
        ctx.dlq_topic
    );

    ctx.transport
        .publish(PublishRequest {
            topic: ctx.dlq_topic,
            key: Some(ctx.correlation_id),
            value: ctx.payload,
            headers: &headers,
        })
        .await?;

    Ok(FailureAction::DeadLetter)
}
